// `subprocess`: programs that are run and waited for
use super::*;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};

/// What becomes of one of the other program's outputs
#[derive(Clone, Copy, PartialEq)]
pub enum To {
    Same,
    Pipe,
    Nowhere,
    /// Errors go where the output goes
    Output,
}

/// Text as it is handed to a program: with the system's line ends
pub fn sent(text: &str) -> Vec<u8> {
    if cfg!(windows) { text.replace('\n', "\r\n").into_bytes() } else { text.as_bytes().to_vec() }
}

pub struct Options {
    pub folder: Option<Str>,
    pub env: Option<Dict<Str, Str>>,
    pub input: Option<Vec<u8>>,
    pub output: To,
    pub errors: To,
    pub timeout: Option<f64>,
    pub check: bool,
    /// How to read what it writes, if as text
    pub text: Option<&'static str>,
}

/// `subprocess.CompletedProcess`
#[derive(Clone)]
pub struct Completed {
    args: Value,
    pub code: i64,
    output: Option<Value>,
    errors: Option<Value>,
}

fn text_of(value: &Option<Value>) -> Option<Str> {
    match value {
        Some(Value::Str(text)) => Some(text.clone()),
        _ => None,
    }
}
fn bytes_of(value: &Option<Value>) -> Option<Bytes> {
    match value {
        Some(Value::Bytes(data)) => Some(data.clone()),
        _ => None,
    }
}

impl Completed {
    pub fn args(&self) -> Value {
        self.args.clone()
    }
    pub fn stdout_text(&self) -> Option<Str> {
        text_of(&self.output)
    }
    pub fn stderr_text(&self) -> Option<Str> {
        text_of(&self.errors)
    }
    pub fn stdout_bytes(&self) -> Option<Bytes> {
        bytes_of(&self.output)
    }
    pub fn stderr_bytes(&self) -> Option<Bytes> {
        bytes_of(&self.errors)
    }
    pub fn check_returncode(&self) -> Res<()> {
        if self.code == 0 {
            return Ok(());
        }
        let parts = (self.output.clone().unwrap_or(Value::None), self.errors.clone().unwrap_or(Value::None));
        Err(Exc::with_parts("subprocess.CalledProcessError", vec![Value::Int(self.code), self.args.clone()], parts))
    }
}

impl Object for Completed {
    fn class_name(&self) -> &'static str {
        "CompletedProcess"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["CompletedProcess"]
    }
    fn address(&self) -> usize {
        self as *const Completed as usize
    }
    fn obj_repr(&self) -> String {
        let mut text = format!("CompletedProcess(args={}, returncode={}", self.args.repr(), self.code);
        for (name, part) in [("stdout", &self.output), ("stderr", &self.errors)] {
            if let Some(part) = part {
                text.push_str(&format!(", {name}={}", part.repr()));
            }
        }
        text + ")"
    }
    fn obj_str(&self) -> String {
        self.obj_repr()
    }
}

/// Why the program could not be started, as Python words it
fn not_started(err: &std::io::Error, program: &Str) -> Exc {
    // Python has Windows look for the program, which says the same of a folder that is not there
    if cfg!(windows) && matches!(err.raw_os_error(), None | Some(3)) && err.kind() == std::io::ErrorKind::NotFound {
        let words = Value::Str(s("The system cannot find the file specified"));
        return Exc::with_args("OSError", vec![Value::Int(2), words, Value::None, Value::Int(2), Value::None]);
    }
    let named = files::system_error(err, program, None);
    if !cfg!(windows) {
        return named;
    }
    // Windows does not say which file
    match named.args().iter().collect::<Vec<Value>>().as_slice() {
        [number, words, ..] => {
            let code = Value::Int(err.raw_os_error().unwrap_or(0).into());
            Exc::with_args("OSError", vec![number.clone(), words.clone(), Value::None, code, Value::None])
        }
        _ => named,
    }
}

fn read_all(from: Option<impl Read + Send + 'static>) -> Option<std::thread::JoinHandle<Vec<u8>>> {
    from.map(|mut from| {
        std::thread::spawn(move || {
            let mut data = Vec::new();
            let _ = from.read_to_end(&mut data);
            data
        })
    })
}

fn wait(child: &mut Child, limit: Option<f64>) -> std::io::Result<Option<std::process::ExitStatus>> {
    let Some(limit) = limit else { return child.wait().map(Some) };
    let start = std::time::Instant::now();
    let mut pause = 1;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if start.elapsed().as_secs_f64() >= limit {
            return Ok(None);
        }
        std::thread::sleep(std::time::Duration::from_millis(pause));
        pause = (pause * 2).min(50);
    }
}

fn exit_code(status: std::process::ExitStatus) -> i64 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return -i64::from(signal);
    }
    let code = status.code().unwrap_or(-1);
    if cfg!(windows) { i64::from(code as u32) } else { i64::from(code) }
}

/// `subprocess.run` for a program and its arguments as a list
pub fn run(args: List<Value>, options: Options) -> Res<Completed> {
    let words = args.iter().map(|a| files::fs_name(&a)).collect::<Res<Vec<Str>>>()?;
    let Some((program, rest)) = words.split_first() else {
        return Err(Exc::new("IndexError", "list index out of range"));
    };
    if words.iter().any(|w| w.contains('\0')) {
        return Err(Exc::new("ValueError", "embedded null character"));
    }
    let mut command = Command::new(&**program);
    command.args(rest.iter().map(|w| &**w));
    if let Some(folder) = &options.folder {
        command.current_dir(&**folder);
    }
    if let Some(env) = &options.env {
        command.env_clear();
        env.items().for_each(|(k, v)| {
            command.env(&*k, &*v);
        });
    }
    let stdio = |to: To| match to {
        To::Pipe => Stdio::piped(),
        To::Nowhere => Stdio::null(),
        _ => Stdio::inherit(),
    };
    if options.input.is_some() {
        command.stdin(Stdio::piped());
    }
    command.stdout(stdio(options.output)).stderr(stdio(options.errors));
    // one pipe for both keeps what they write in its order
    let mut joined = None;
    if options.errors == To::Output {
        match options.output {
            To::Pipe => {
                let (from, to) = std::io::pipe().map_err(|e| not_started(&e, program))?;
                let second = to.try_clone().map_err(|e| not_started(&e, program))?;
                command.stdout(to).stderr(second);
                joined = Some(from);
            }
            To::Nowhere => {
                command.stderr(Stdio::null());
            }
            _ => {
                command.stderr(std::io::stdout());
            }
        }
    }
    flush();
    let mut child = command.spawn().map_err(|e| not_started(&e, program))?;
    // it holds the other ends of a shared pipe
    drop(command);
    let input = options.input;
    let limit = options.timeout;
    let (ended, output, errors) = thread::blocking(move || {
        let writer = child.stdin.take().zip(input).map(|(mut to, data)| {
            std::thread::spawn(move || {
                let _ = to.write_all(&data);
            })
        });
        let output = if joined.is_some() { read_all(joined) } else { read_all(child.stdout.take()) };
        let errors = read_all(child.stderr.take());
        let ended = wait(&mut child, limit);
        if !matches!(ended, Ok(Some(_))) {
            let _ = child.kill();
            let _ = child.wait();
            // something it started may still hold the pipes
            return (ended, None, None);
        }
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        let all = |reader: Option<std::thread::JoinHandle<Vec<u8>>>| reader.map(|r| r.join().unwrap_or_default());
        (ended, all(output), all(errors))
    });
    let args = Value::List(args);
    let status = match ended {
        Ok(Some(status)) => status,
        Ok(None) => {
            let limit = Value::Float(limit.unwrap_or(0.0));
            let limit = match limit {
                Value::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => Value::Int(f as i64),
                other => other,
            };
            return Err(Exc::with_parts("subprocess.TimeoutExpired", vec![args, limit], (Value::None, Value::None)));
        }
        Err(e) => return Err(files::system_error(&e, program, None)),
    };
    let read = |data: Option<Vec<u8>>| -> Res<Option<Value>> {
        let Some(data) = data else { return Ok(None) };
        let data = Bytes::from(data);
        let Some(errors) = options.text else { return Ok(Some(Value::Bytes(data))) };
        let text = data.decode("utf-8", errors)?;
        let text = if text.contains('\r') { Str::from(text.replace("\r\n", "\n").replace('\r', "\n")) } else { text };
        Ok(Some(Value::Str(text)))
    };
    let made = Completed { args, code: exit_code(status), output: read(output)?, errors: read(errors)? };
    if options.check {
        made.check_returncode()?;
    }
    Ok(made)
}
