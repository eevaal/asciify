// User-selected video only. Each helper owns one session and a serial output queue.
import AppKit
import AVFoundation
import ScreenCaptureKit

final class Capture: NSObject, SCContentSharingPickerObserver, SCStreamOutput,
                     SCStreamDelegate, AVCaptureVideoDataOutputSampleBufferDelegate {
    private let frames = DispatchQueue(label: "asciify.frames")
    private var screen: SCStream?
    private var camera: AVCaptureSession?
    private var packed = Data()

    func pickScreen() {
        let picker = SCContentSharingPicker.shared
        var config = SCContentSharingPickerConfiguration()
        config.allowedPickerModes = [.singleWindow, .singleDisplay]
        config.allowsChangingSelectedContent = false
        picker.defaultConfiguration = config
        picker.add(self)
        picker.isActive = true
        picker.present()
    }

    func contentSharingPicker(_ picker: SCContentSharingPicker,
                              didCancelFor stream: SCStream?) { exit(2) }

    func contentSharingPickerStartDidFailWithError(_ error: Error) { exit(4) }

    func contentSharingPicker(_ picker: SCContentSharingPicker,
                              didUpdateWith filter: SCContentFilter, for stream: SCStream?) {
        DispatchQueue.main.async {
            guard self.screen == nil else { return }
            let config = SCStreamConfiguration()
            let scale = CGFloat(filter.pointPixelScale)
            let size = filter.contentRect.size
            let factor = min(scale, 1920 / max(size.width, 1), 1080 / max(size.height, 1))
            config.width = max(1, Int(size.width * factor))
            config.height = max(1, Int(size.height * factor))
            config.pixelFormat = kCVPixelFormatType_32BGRA
            config.colorSpaceName = CGColorSpace.sRGB
            config.capturesAudio = false
            config.queueDepth = 3
            config.minimumFrameInterval = CMTime(value: 1, timescale: 30)
            let session = SCStream(filter: filter, configuration: config, delegate: self)
            self.screen = session
            do {
                try session.addStreamOutput(self, type: .screen, sampleHandlerQueue: self.frames)
                session.startCapture { error in
                    if let error { self.failScreen(error) }
                }
            } catch { self.failScreen(error) }
        }
    }

    private func failScreen(_ error: Error) -> Never {
        let code = (error as NSError).code
        exit(code == SCStreamError.Code.userDeclined.rawValue ? 3 : 6)
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) { failScreen(error) }

    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer,
                of type: SCStreamOutputType) {
        guard type == .screen,
              let attachments = CMSampleBufferGetSampleAttachmentsArray(buffer, createIfNecessary: false)
                  as? [[SCStreamFrameInfo: Any]],
              let raw = attachments.first?[.status] as? Int,
              SCFrameStatus(rawValue: raw) == .complete else { return }
        send(buffer)
    }

    func pickCamera() {
        let devices = AVCaptureDevice.DiscoverySession(
            deviceTypes: [.builtInWideAngleCamera, .external, .continuityCamera],
            mediaType: .video, position: .unspecified).devices
        guard !devices.isEmpty else { exit(6) }
        let prompt = NSAlert()
        prompt.messageText = "Select a camera for ASCIIFY"
        let menu = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 280, height: 28))
        for (index, device) in devices.enumerated() {
            menu.addItem(withTitle: "\(index + 1). \(device.localizedName)")
        }
        prompt.accessoryView = menu
        prompt.addButton(withTitle: "Start camera")
        prompt.addButton(withTitle: "Cancel")
        guard prompt.runModal() == .alertFirstButtonReturn else { exit(2) }
        let device = devices[menu.indexOfSelectedItem]
        AVCaptureDevice.requestAccess(for: .video) { granted in
            guard granted else { exit(3) }
            DispatchQueue.main.async { self.openCamera(device) }
        }
    }

    private func openCamera(_ device: AVCaptureDevice) {
        let session = AVCaptureSession()
        let video = AVCaptureVideoDataOutput()
        guard let input = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(input) else { exit(6) }
        session.addInput(input)
        if session.canSetSessionPreset(.hd1280x720) { session.sessionPreset = .hd1280x720 }
        guard session.canAddOutput(video) else { exit(5) }
        session.addOutput(video)
        guard video.availableVideoPixelFormatTypes.contains(kCVPixelFormatType_32BGRA) else { exit(5) }
        video.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
        video.alwaysDiscardsLateVideoFrames = true
        video.setSampleBufferDelegate(self, queue: frames)
        let center = NotificationCenter.default
        center.addObserver(forName: AVCaptureDevice.wasDisconnectedNotification,
                           object: device, queue: nil) { _ in exit(6) }
        center.addObserver(forName: AVCaptureSession.runtimeErrorNotification,
                           object: session, queue: nil) { _ in
            exit(AVCaptureDevice.authorizationStatus(for: .video) == .authorized ? 6 : 3)
        }
        center.addObserver(forName: AVCaptureSession.wasInterruptedNotification,
                           object: session, queue: nil) { _ in exit(6) }
        camera = session
        session.startRunning()
        guard session.isRunning else { exit(6) }
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer,
                       from connection: AVCaptureConnection) {
        guard AVCaptureDevice.authorizationStatus(for: .video) == .authorized else { exit(3) }
        send(sampleBuffer)
    }

    private func send(_ buffer: CMSampleBuffer) {
        guard let image = buffer.imageBuffer,
              CVPixelBufferGetPixelFormatType(image) == kCVPixelFormatType_32BGRA,
              CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess else { exit(5) }
        let w = CVPixelBufferGetWidth(image), h = CVPixelBufferGetHeight(image)
        let stride = CVPixelBufferGetBytesPerRow(image)
        guard let base = CVPixelBufferGetBaseAddress(image),
              w > 0, h > 0, w <= 8192, h <= 8192, w*h <= 16777216, stride >= w*4 else { exit(5) }
        packed.count = 8 + w*h*4
        packed.withUnsafeMutableBytes { (bytes: UnsafeMutableRawBufferPointer) in
            bytes.storeBytes(of: UInt32(w).littleEndian, as: UInt32.self)
            bytes.storeBytes(of: UInt32(h).littleEndian, toByteOffset: 4, as: UInt32.self)
            for y in 0..<h {
                memcpy(bytes.baseAddress! + 8 + y*w*4, base + y*stride, w*4)
            }
        }
        CVPixelBufferUnlockBaseAddress(image, .readOnly)
        do { try FileHandle.standardOutput.write(contentsOf: packed) } catch { exit(0) }
    }

    func stop() {
        if let screen {
            SCContentSharingPicker.shared.isActive = false
            screen.stopCapture { _ in exit(0) }
        } else {
            camera?.stopRunning()
            exit(0)
        }
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let capture = Capture()
DispatchQueue.global().async {
    _ = FileHandle.standardInput.readData(ofLength: 1)
    DispatchQueue.main.async { capture.stop() }
    DispatchQueue.global().asyncAfter(deadline: .now() + 1) { exit(0) }
}
DispatchQueue.main.async {
    app.activate(ignoringOtherApps: true)
    switch CommandLine.arguments.last {
    case "screen": capture.pickScreen()
    case "camera": capture.pickCamera()
    default: exit(4)
    }
}
app.run()
