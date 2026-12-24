//! เปิด process ลูกโดยไม่มีหน้าต่าง console และให้ตายตามโปรแกรมหลักเสมอ

use crate::{MediaError, Result};
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};

pub fn command<I, S>(tool: &Path, args: I) -> Command
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut cmd = Command::new(tool);
    cmd.args(args).stdin(Stdio::null());
    set_flags(&mut cmd, 0);
    cmd
}

/// ให้การเล่นและหน้าจอได้ใช้ CPU ก่อน
pub fn background_command<I, S>(tool: &Path, args: I) -> Command
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
    let mut cmd = command(tool, args);
    set_flags(&mut cmd, BELOW_NORMAL_PRIORITY_CLASS);
    cmd
}

#[cfg(windows)]
fn set_flags(cmd: &mut Command, flags: u32) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW | flags);
}

#[cfg(not(windows))]
fn set_flags(_: &mut Command, _: u32) {}

pub fn spawn(mut cmd: Command) -> Result<Child> {
    let child = cmd.spawn().map_err(|source| MediaError::Spawn {
        tool: cmd.get_program().into(),
        source,
    })?;
    tie_to_parent(&child);
    Ok(child)
}

/// รันจนจบ คืน stdout ถ้าไม่สำเร็จคืนข้อความจาก stderr
pub fn run(mut cmd: Command) -> Result<Vec<u8>> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let Output {
        status,
        stdout,
        stderr,
    } = spawn(cmd)?.wait_with_output()?;
    if status.success() {
        Ok(stdout)
    } else {
        Err(MediaError::Failed {
            stderr: String::from_utf8_lossy(&stderr).trim().to_owned(),
        })
    }
}

#[cfg(windows)]
fn tie_to_parent(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use std::sync::LazyLock;
    use win32job::{ExtendedLimitInfo, Job};

    // Windows ปิด handle ของ job เมื่อโปรแกรมจบหรือล่ม แล้วปิด process ใน job ให้เอง
    static JOB: LazyLock<Option<Job>> = LazyLock::new(|| {
        let mut limits = ExtendedLimitInfo::new();
        limits.limit_kill_on_job_close();
        Job::create_with_limit_info(&limits)
            .inspect_err(|e| tracing::warn!("cannot create job object: {e}"))
            .ok()
    });
    if let Some(job) = JOB.as_ref()
        && let Err(e) = job.assign_process(child.as_raw_handle() as isize)
    {
        // process ที่จบเร็วมากอาจเข้า job ไม่ทัน ซึ่งไม่เป็นปัญหา
        tracing::debug!("child not added to job: {e}");
    }
}

#[cfg(not(windows))]
fn tie_to_parent(_: &Child) {}
