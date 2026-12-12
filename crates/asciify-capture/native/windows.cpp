// A private STA for the system picker. Only this process owns WinRT devices.
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shobjidl_core.h>
#include <d3d11.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Devices.Enumeration.h>
#include <winrt/Windows.Graphics.h>
#include <winrt/Windows.Graphics.DirectX.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <winrt/Windows.Graphics.Imaging.h>
#include <winrt/Windows.Media.Capture.h>
#include <winrt/Windows.Media.Capture.Frames.h>
#include <winrt/Windows.Media.MediaProperties.h>
#include <winrt/Windows.Storage.Streams.h>
#include <atomic>
#include <mutex>
#include <string_view>
#include <thread>

using namespace winrt;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace winrt::Windows::Graphics::Imaging;
using namespace winrt::Windows::Media::Capture;
using namespace winrt::Windows::Media::Capture::Frames;
using namespace winrt::Windows::Devices::Enumeration;
using namespace std::chrono_literals;
static std::atomic<int> terminal{-1};

static void pump() {
    MSG msg;
    while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    std::this_thread::sleep_for(2ms);
}

template<class Operation> auto wait_for_result(Operation op) {
    while (op.Status() == winrt::Windows::Foundation::AsyncStatus::Started) {
        if (terminal >= 0) throw terminal.load();
        pump();
    }
    return op.GetResults();
}

static void write_bytes(void const* data, DWORD size) {
    auto cursor = static_cast<BYTE const*>(data);
    while (size) {
        DWORD sent = 0;
        if (!WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), cursor, size, &sent, nullptr) || !sent)
            throw 0;
        cursor += sent;
        size -= sent;
    }
}

static void check_size(int w, int h) {
    if (w <= 0 || h <= 0 || w > 8192 || h > 8192 || w * h > 16777216) throw 5;
}

static void send_bitmap(SoftwareBitmap bitmap) {
    int size[] = {bitmap.PixelWidth(), bitmap.PixelHeight()};
    check_size(size[0], size[1]);
    if (bitmap.BitmapPixelFormat() != BitmapPixelFormat::Bgra8)
        bitmap = SoftwareBitmap::Convert(bitmap, BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore);
    DWORD length = size[0] * size[1] * 4;
    static winrt::Windows::Storage::Streams::Buffer storage(4);
    if (storage.Capacity() < length)
        storage = winrt::Windows::Storage::Streams::Buffer(length);
    bitmap.CopyToBuffer(storage);
    if (storage.Length() != length) throw 5;
    write_bytes(size, sizeof(size));
    write_bytes(storage.data(), length);
}

static void screen() {
    if (!GraphicsCaptureSession::IsSupported()) throw 4;
    auto owner = CreateWindowExW(0, L"STATIC", L"ASCIIFY Capture", WS_OVERLAPPED | WS_VISIBLE,
        CW_USEDEFAULT, CW_USEDEFAULT, 360, 80, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!owner) throw 4;
    GraphicsCapturePicker picker;
    check_hresult(picker.as<IInitializeWithWindow>()->Initialize(owner));
    auto item = wait_for_result(picker.PickSingleItemAsync());
    DestroyWindow(owner);
    if (!item) throw 2;
    item.Closed([](auto&&, auto&&) { terminal = 6; });
    com_ptr<ID3D11Device> device;
    check_hresult(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION, device.put(), nullptr, nullptr));
    com_ptr<::IInspectable> inspectable;
    check_hresult(CreateDirect3D11DeviceFromDXGIDevice(device.as<IDXGIDevice>().get(), inspectable.put()));
    auto direct = inspectable.as<Direct3D11::IDirect3DDevice>();
    auto size = item.Size();
    check_size(size.Width, size.Height);
    constexpr auto format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
    auto pool = Direct3D11CaptureFramePool::CreateFreeThreaded(direct, format, 2, size);
    auto session = pool.CreateCaptureSession(item);
    session.StartCapture();
    while (terminal < 0) {
        pump();
        auto frame = pool.TryGetNextFrame();
        if (!frame) continue;
        auto next = frame.ContentSize();
        if (!next.Width || !next.Height) continue;
        check_size(next.Width, next.Height);
        if (next.Width != size.Width || next.Height != size.Height) {
            frame.Close();
            size = next;
            pool.Recreate(direct, format, 2, size);
            continue;
        }
        send_bitmap(wait_for_result(SoftwareBitmap::CreateCopyFromSurfaceAsync(frame.Surface())));
        frame.Close();
    }
    session.Close();
    pool.Close();
}

static void camera() {
    auto devices = wait_for_result(DeviceInformation::FindAllAsync(DeviceClass::VideoCapture));
    if (!devices.Size()) throw 6;
    hstring id;
    for (auto device : devices) {
        auto prompt = L"Use " + std::wstring(device.Name().c_str()) + L" for a local ASCII preview?\nChoose No for the next device.";
        int answer = MessageBoxW(nullptr, prompt.c_str(), L"ASCIIFY Camera", MB_YESNOCANCEL | MB_SETFOREGROUND);
        if (answer == IDYES) { id = device.Id(); break; }
        if (answer != IDNO) throw 2;
    }
    if (id.empty()) throw 2;
    MediaCaptureInitializationSettings settings;
    settings.VideoDeviceId(id);
    settings.StreamingCaptureMode(StreamingCaptureMode::Video);
    settings.MemoryPreference(MediaCaptureMemoryPreference::Cpu);
    MediaCapture capture;
    capture.Failed([](auto&&, auto&&) { terminal = 6; });
    wait_for_result(capture.InitializeAsync(settings));
    MediaFrameSource source{nullptr};
    for (auto pair : capture.FrameSources()) {
        auto info = pair.Value().Info();
        if (info.SourceKind() != MediaFrameSourceKind::Color) continue;
        if (info.MediaStreamType() == MediaStreamType::VideoPreview ||
            info.MediaStreamType() == MediaStreamType::VideoRecord) {
            source = pair.Value();
            break;
        }
    }
    if (!source) throw 5;
    auto reader = wait_for_result(capture.CreateFrameReaderAsync(source,
        winrt::Windows::Media::MediaProperties::MediaEncodingSubtypes::Bgra8()));
    reader.AcquisitionMode(MediaFrameReaderAcquisitionMode::Realtime);
    // TryAcquireLatestFrame belongs in FrameArrived. Do not queue callbacks
    // behind a slow pipe or allow concurrent writers to interleave samples.
    static std::mutex writer;
    static std::atomic<ULONGLONG> last{GetTickCount64()};
    auto token = reader.FrameArrived([](MediaFrameReader const& sender, auto const&) {
        std::unique_lock lock(writer, std::try_to_lock);
        if (!lock || terminal >= 0) return;
        try {
            auto frame = sender.TryAcquireLatestFrame();
            if (!frame) return;
            auto video = frame.VideoMediaFrame();
            if (!video || !video.SoftwareBitmap()) throw 5;
            send_bitmap(video.SoftwareBitmap());
            last = GetTickCount64();
            frame.Close();
        } catch (int code) { terminal = code; }
          catch (hresult_access_denied const&) { terminal = 3; }
          catch (...) { terminal = 6; }
    });
    if (wait_for_result(reader.StartAsync()) != MediaFrameReaderStartStatus::Success) throw 6;
    while (terminal < 0) {
        pump();
        auto previous = last.load();
        if (GetTickCount64() - previous > 5000) terminal = 6;
    }
    reader.FrameArrived(token);
    auto stop = reader.StopAsync();
    while (stop.Status() == winrt::Windows::Foundation::AsyncStatus::Started) pump();
    stop.GetResults();
    reader.Close();
    capture.Close();
}

int main(int argc, char** argv) {
    if (argc != 2) return 4;
    std::thread([] {
        BYTE byte;
        DWORD count;
        ReadFile(GetStdHandle(STD_INPUT_HANDLE), &byte, 1, &count, nullptr);
        terminal = 0;
        std::this_thread::sleep_for(500ms);
        ExitProcess(0);
    }).detach();
    try {
        init_apartment(apartment_type::single_threaded);
        if (std::string_view(argv[1]) == "screen") screen();
        else if (std::string_view(argv[1]) == "camera") camera();
        else return 4;
        return terminal.load();
    } catch (int code) { return code; }
      catch (hresult_access_denied const&) { return 3; }
      catch (...) { return 6; }
}
