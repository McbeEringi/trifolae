//! Console attachment for command-line modes of the GUI-subsystem executable.

const ATTACH_PARENT_PROCESS: u32 = u32::MAX;

/// Attach CLI invocations to the console that launched the process.
///
/// Release builds use the Windows GUI subsystem to avoid creating a console
/// window when the application is launched from Explorer. CLI modes call this
/// before writing to stdout or stderr.
pub(crate) fn attach_parent() {
    // SAFETY: AttachConsole has no pointer arguments and is safe to invoke once
    // during process startup. Failure (for example, no parent console) is benign.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn AttachConsole(process_id: u32) -> i32;
}
