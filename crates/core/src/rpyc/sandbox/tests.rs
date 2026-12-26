use super::*;

#[test]
fn bad_frame_lengths_or_early_eof_cannot_supply_a_script() {
    for header in [0u32, 10, LIMIT as u32 + 1] {
        let mut read = io::Cursor::new(header.to_le_bytes());
        assert!(exchange(&mut Vec::new(), &mut read, b"sample").is_err());
    }
}

#[test]
#[ignore = "Requires a prepared runtime and normal Windows AppContainer support"]
fn appcontainer_cancellation_and_timeout_stop_io_and_remove_the_runtime() {
    for cancel in [true, false] {
        let mut worker = Worker::start().unwrap();
        let path = worker._runtime.dir.clone();
        let deadline = if cancel {
            Duration::from_secs(10)
        } else {
            Duration::ZERO
        };
        let err = worker
            .request(vec![1; 128 << 10], &|| cancel, deadline)
            .unwrap_err();
        assert!(if cancel {
            err == STOP
        } else {
            err.contains("超时")
        });
        drop(worker);
        assert!(!path.exists());
    }
}

#[test]
#[ignore = "Requires a prepared runtime and normal Windows AppContainer support"]
fn appcontainer_is_read_only_without_host_variables_or_process_creation() {
    let runtime = runtime::Runtime::prepare().unwrap();
    // Use a disposable probe in place of the helper, never an input from a game.
    std::fs::write(runtime.dir.join("worker.py"), br#"
import os, sys
assert "PATH" not in os.environ and "DROPLINGO_API_KEY" not in os.environ
try:
    open("marker", "wb").close()
except PermissionError:
    pass
else:
    raise AssertionError("can write to the worker directory")
import _winapi
class Startup:
    dwFlags = wShowWindow = 0
    hStdInput = hStdOutput = hStdError = None
    lpAttributeList = {}
try:
    _winapi.CreateProcess(sys.executable, "python.exe -V", None, None, False, 0, None, None, Startup())
except OSError as e:
    assert e.winerror in (5, 1816)  # Access denied or job process quota.
else:
    raise AssertionError("can spawn processes")
print("isolated")
"#).unwrap();
    let (_process, _writer, mut reader) = process::launch(&runtime).unwrap();
    let mut report = Vec::new();
    reader.read_to_end(&mut report).unwrap();
    assert_eq!(String::from_utf8_lossy(&report).trim(), "isolated");
}
