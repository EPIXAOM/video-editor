//! รับและส่งข้อมูลดิบกับ FFmpeg ถ้า drop กลางทาง process จะถูกปิด

use crate::{MediaError, Result, process};
use std::io::{ErrorKind, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread::JoinHandle;

/// process ที่ถูกปิดเมื่อ drop และเก็บข้อความ error ไว้
struct Guarded {
    child: Child,
    stderr: Option<JoinHandle<String>>,
}

impl Guarded {
    fn spawn(mut cmd: Command) -> Result<Self> {
        cmd.stderr(Stdio::piped());
        let mut child = process::spawn(cmd)?;
        // ต้องอ่าน stderr ตลอด ไม่อย่างนั้น FFmpeg จะค้างเมื่อ pipe เต็ม
        let stderr = child.stderr.take().map(|mut err| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = err.read_to_end(&mut bytes);
                String::from_utf8_lossy(&bytes).trim().to_owned()
            })
        });
        Ok(Self { child, stderr })
    }

    fn finish(&mut self) -> Result<()> {
        let status = self.child.wait()?;
        let stderr = self.stderr.take().and_then(|t| t.join().ok());
        if status.success() {
            Ok(())
        } else {
            Err(MediaError::Failed {
                stderr: stderr.unwrap_or_default(),
            })
        }
    }
}

impl Drop for Guarded {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// ส่งข้อมูลดิบเข้า FFmpeg
pub struct Sink {
    process: Guarded,
    stdin: Option<ChildStdin>,
}

impl Sink {
    pub fn open(mut cmd: Command) -> Result<Self> {
        cmd.stdin(Stdio::piped()).stdout(Stdio::null());
        let mut process = Guarded::spawn(cmd)?;
        let stdin = process.child.stdin.take();
        Ok(Self { process, stdin })
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        let Some(stdin) = &mut self.stdin else {
            return Err(std::io::Error::from(ErrorKind::BrokenPipe).into());
        };
        if let Err(e) = stdin.write_all(bytes) {
            // FFmpeg หยุดเอง สาเหตุจริงอยู่ใน stderr
            self.stdin = None;
            self.process.finish()?;
            return Err(e.into());
        }
        Ok(())
    }

    /// บอกว่าหมดแล้ว และรอจนเขียนไฟล์เสร็จ
    pub fn finish(mut self) -> Result<()> {
        self.stdin = None;
        self.process.finish()
    }
}

/// อ่านข้อมูลดิบจาก FFmpeg
pub struct Pipe {
    process: Guarded,
    stdout: ChildStdout,
}

impl Pipe {
    pub fn open(mut cmd: Command) -> Result<Self> {
        cmd.stdout(Stdio::piped());
        let mut process = Guarded::spawn(cmd)?;
        let Some(stdout) = process.child.stdout.take() else {
            unreachable!("stdout was requested as a pipe");
        };
        Ok(Self { process, stdout })
    }

    /// อ่านจนเต็ม `buffer` ถ้าได้น้อยกว่านั้นแปลว่าจบแล้ว
    pub fn read(&mut self, buffer: &mut [u8]) -> Result<usize> {
        let mut filled = 0;
        while filled < buffer.len() {
            match self.read_some(&mut buffer[filled..])? {
                0 => break,
                n => filled += n,
            }
        }
        Ok(filled)
    }

    /// คืนเท่าที่มีโดยไม่รอให้เต็ม 0 คือจบแล้ว
    pub fn read_some(&mut self, buffer: &mut [u8]) -> Result<usize> {
        loop {
            match self.stdout.read(buffer) {
                Ok(0) => {
                    self.process.finish()?;
                    return Ok(0);
                }
                Ok(n) => return Ok(n),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
}
