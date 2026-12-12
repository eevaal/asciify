//! Private, local protocol. Stdout carries little-endian width, height and packed
//! opaque BGRA. Stdin EOF requests teardown. Exit codes convey terminal status.
use std::{
    io::{self, Read},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use super::{CaptureError, Producer, Result, Source};

fn command(source: Source) -> Result<Command> {
    let mut command = if cfg!(target_os = "linux") {
        let mut python = Command::new("/usr/bin/python3");
        python.args(["-I", "-c", include_str!("../native/linux.py")]);
        python
    } else if let Some(helper) = option_env!("ASCIIFY_HELPER") {
        Command::new(helper)
    } else {
        return Err(CaptureError::Unsupported);
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW keeps the helper console out of the desktop picker.
        command.creation_flags(0x0800_0000);
    }
    command.arg(if source == Source::Screen {
        "screen"
    } else {
        "camera"
    });
    Ok(command)
}

fn exit_error(code: Option<i32>) -> CaptureError {
    match code {
        Some(2) => CaptureError::Cancelled,
        Some(3) => CaptureError::Denied,
        Some(4) => CaptureError::Unsupported,
        Some(5) => CaptureError::Format,
        _ => CaptureError::Unavailable,
    }
}

pub(super) fn run(source: Source, producer: Producer) -> Result<()> {
    if producer.stopped() {
        return Ok(());
    }
    supervise(command(source)?, producer)
}

fn supervise(mut command: Command, producer: Producer) -> Result<()> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| CaptureError::Unsupported)?;
    let pipe = child.stdout.take().unwrap();
    let slot = producer.slot.clone();
    let reader = match thread::Builder::new()
        .name("capture pipe".into())
        .spawn(move || read_frames(pipe, producer))
    {
        Ok(reader) => reader,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CaptureError::Worker);
        }
    };
    // The reader may be inside read_exact while a permission prompt or driver
    // stalls. Keep cancellation independent from both that read and the GUI.
    let mut shutdown = None;
    let mut forced = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(CaptureError::Worker);
            }
            Ok(None) => {}
        }
        if slot.lock().unwrap().stopped || reader.is_finished() {
            drop(child.stdin.take());
            if shutdown.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(700) {
                forced = true;
                let _ = child.kill();
                break child.wait().map_err(|_| CaptureError::Worker);
            }
        }
        thread::park_timeout(Duration::from_millis(10));
    };
    let read = reader.join().map_err(|_| CaptureError::Worker)?;
    let status = status?;
    if forced {
        return Err(CaptureError::Timeout);
    }
    if slot.lock().unwrap().stopped {
        return Ok(());
    }
    read?;
    Err(exit_error(status.code()))
}

fn read_frames(mut pipe: impl Read, producer: Producer) -> Result<()> {
    while !producer.stopped() {
        let mut header = [0; 8];
        if pipe.read_exact(&mut header).is_err() {
            break;
        }
        let received = Instant::now();
        let [w, h] = header.as_chunks::<4>().0 else {
            unreachable!()
        };
        let (w, h) = (u32::from_le_bytes(*w), u32::from_le_bytes(*h));
        let Some(mut bytes) = producer.acquire(w, h)? else {
            let len = u64::from(w) * u64::from(h) * 4;
            if io::copy(&mut pipe.by_ref().take(len), &mut io::sink()).ok() != Some(len) {
                break;
            }
            continue;
        };
        if pipe.read_exact(&mut bytes).is_err() {
            break;
        }
        producer.publish(bytes, w, h, received)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[cfg(unix)]
    #[test]
    fn stalled_read_is_interruptible_and_helper_is_reaped() {
        let slot = Arc::new(Mutex::default());
        let producer = Producer::new(1, slot.clone());
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exec sleep 30"]);
        let worker = thread::spawn(move || supervise(command, producer));
        thread::sleep(Duration::from_millis(50));
        slot.lock().unwrap().stopped = true;
        assert_eq!(worker.join().unwrap(), Err(CaptureError::Timeout));
    }

    #[test]
    fn malformed_and_truncated_input_never_publish() {
        let slot = Arc::new(Mutex::default());
        let read = |data: &[u8]| read_frames(data, Producer::new(1, slot.clone()));
        assert_eq!(read(&[255; 8]), Err(CaptureError::Format));
        read(&[1, 0, 0, 0, 1, 0, 0, 0, 1, 2, 3]).unwrap();
        assert!(slot.lock().unwrap().pending.is_none());
        read(&[1, 0, 0, 0, 1, 0, 0, 0, 1, 2, 3, 255]).unwrap();
        assert_eq!(slot.lock().unwrap().counts.received, 1);
    }

    #[test]
    fn reports_permission_picker_and_unavailable_failures_separately() {
        assert_eq!(exit_error(Some(2)), CaptureError::Cancelled);
        assert_eq!(exit_error(Some(3)), CaptureError::Denied);
        assert_eq!(exit_error(Some(4)), CaptureError::Unsupported);
        assert_eq!(exit_error(Some(6)), CaptureError::Unavailable);
    }
}
