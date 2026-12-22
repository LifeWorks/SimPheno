//! `Api_common.err_result_of_exceptions` of the errors `KaSaAgent` sends
//! (`Exception_without_parameter.pp_caught` / `pp_uncaught`, with
//! `Utils.pp_exception`), all printed in `@[<h>` boxes: plain text.

use kappa_params::exception_without_parameter as ewp;
use kappa_params::exn::{CaughtException, Exn, UncaughtException, UnixErrorCode};

/// `Unix.error_message` (`strerror`)
fn unix_error_message(e: &UnixErrorCode) -> String {
    let n = match e {
        UnixErrorCode::Unknown(n) => *n as i32,
        UnixErrorCode::Named(s) => match s.as_str() {
            "E2BIG" => libc::E2BIG,
            "EACCES" => libc::EACCES,
            "EAGAIN" => libc::EAGAIN,
            "EBADF" => libc::EBADF,
            "EBUSY" => libc::EBUSY,
            "ECHILD" => libc::ECHILD,
            "EDEADLK" => libc::EDEADLK,
            "EDOM" => libc::EDOM,
            "EEXIST" => libc::EEXIST,
            "EFAULT" => libc::EFAULT,
            "EFBIG" => libc::EFBIG,
            "EINTR" => libc::EINTR,
            "EINVAL" => libc::EINVAL,
            "EIO" => libc::EIO,
            "EISDIR" => libc::EISDIR,
            "EMFILE" => libc::EMFILE,
            "EMLINK" => libc::EMLINK,
            "ENAMETOOLONG" => libc::ENAMETOOLONG,
            "ENFILE" => libc::ENFILE,
            "ENODEV" => libc::ENODEV,
            "ENOENT" => libc::ENOENT,
            "ENOEXEC" => libc::ENOEXEC,
            "ENOLCK" => libc::ENOLCK,
            "ENOMEM" => libc::ENOMEM,
            "ENOSPC" => libc::ENOSPC,
            "ENOSYS" => libc::ENOSYS,
            "ENOTDIR" => libc::ENOTDIR,
            "ENOTEMPTY" => libc::ENOTEMPTY,
            "ENOTTY" => libc::ENOTTY,
            "ENXIO" => libc::ENXIO,
            "EPERM" => libc::EPERM,
            "EPIPE" => libc::EPIPE,
            "ERANGE" => libc::ERANGE,
            "EROFS" => libc::EROFS,
            "ESPIPE" => libc::ESPIPE,
            "ESRCH" => libc::ESRCH,
            "EXDEV" => libc::EXDEV,
            "EWOULDBLOCK" => libc::EWOULDBLOCK,
            "EINPROGRESS" => libc::EINPROGRESS,
            "EALREADY" => libc::EALREADY,
            "ENOTSOCK" => libc::ENOTSOCK,
            "EDESTADDRREQ" => libc::EDESTADDRREQ,
            "EMSGSIZE" => libc::EMSGSIZE,
            "EPROTOTYPE" => libc::EPROTOTYPE,
            "ENOPROTOOPT" => libc::ENOPROTOOPT,
            "EPROTONOSUPPORT" => libc::EPROTONOSUPPORT,
            "ESOCKTNOSUPPORT" => libc::ESOCKTNOSUPPORT,
            "EOPNOTSUPP" => libc::EOPNOTSUPP,
            "EPFNOSUPPORT" => libc::EPFNOSUPPORT,
            "EAFNOSUPPORT" => libc::EAFNOSUPPORT,
            "EADDRINUSE" => libc::EADDRINUSE,
            "EADDRNOTAVAIL" => libc::EADDRNOTAVAIL,
            "ENETDOWN" => libc::ENETDOWN,
            "ENETUNREACH" => libc::ENETUNREACH,
            "ENETRESET" => libc::ENETRESET,
            "ECONNABORTED" => libc::ECONNABORTED,
            "ECONNRESET" => libc::ECONNRESET,
            "ENOBUFS" => libc::ENOBUFS,
            "EISCONN" => libc::EISCONN,
            "ENOTCONN" => libc::ENOTCONN,
            "ESHUTDOWN" => libc::ESHUTDOWN,
            "ETOOMANYREFS" => libc::ETOOMANYREFS,
            "ETIMEDOUT" => libc::ETIMEDOUT,
            "ECONNREFUSED" => libc::ECONNREFUSED,
            "EHOSTDOWN" => libc::EHOSTDOWN,
            "EHOSTUNREACH" => libc::EHOSTUNREACH,
            "ELOOP" => libc::ELOOP,
            "EOVERFLOW" => libc::EOVERFLOW,
            _ => 0,
        },
    };
    // SAFETY: strerror returns a valid C string
    unsafe { std::ffi::CStr::from_ptr(libc::strerror(n)) }.to_string_lossy().into_owned()
}

/// `Exception_without_parameter.pp_exception`
fn pp_exception(o: &mut String, e: &Exn) {
    match e {
        Exn::Uncaught(x) => {
            o.push_str("Uncaught_exception(");
            pp_uncaught(o, x);
            o.push(')');
        }
        Exn::Caught(x) => {
            o.push_str("Caught_exception(");
            pp_caught(o, x);
            o.push(')');
        }
        // Utils.pp_exception
        Exn::Exit => o.push_str("Exit"),
        Exn::NotFound => o.push_str("Not_found"),
        Exn::ArgBad(x) => o.push_str(&format!("Arg.Bad({x})")),
        Exn::SysBreak => o.push_str("Sys.Break"),
        Exn::StackEmpty => o.push_str("Stack.Empty"),
        Exn::QueueEmpty => o.push_str("Queue.Empty"),
        Exn::StreamError(x) => o.push_str(&format!("Stream.Error {x}")),
        Exn::StreamFailure => o.push_str("Stream.Failure"),
        Exn::ArgHelp(x) => o.push_str(&format!("Arg.Help({x})")),
        Exn::ParseError => o.push_str("Parsing.Parse_error"),
        Exn::ScanFailure(x) => o.push_str(&format!("Scanf.Scan.failure({x})")),
        Exn::LazyUndefined => o.push_str("Lazy.Undefined"),
        Exn::UnixError(er, x, y) => o.push_str(&format!("UnixLabels.Unix_error({},{x},{y})", unix_error_message(er))),
        Exn::Failure(x) => o.push_str(&format!("Failure({x})")),
        Exn::StackOverflow => o.push_str("Stack_overflow"),
        e => o.push_str(&e.to_printexc()),
    }
}

/// `pp_uncaught`
fn pp_uncaught(o: &mut String, x: &UncaughtException) {
    if let Some(f) = &x.file_name {
        o.push_str(&format!("file_name: {f}; "));
    }
    if let Some(m) = &x.message {
        o.push_str(&format!("message: {m}; "));
    }
    o.push_str("exception: ");
    pp_exception(o, &x.alarm);
}

/// `pp_caught`
fn pp_caught(o: &mut String, x: &CaughtException) {
    o.push_str("calling_stack: ");
    o.push_str(&x.calling_stack.join(" "));
    o.push_str("; ");
    pp_uncaught(o, &x.uncaught_exception);
}

/// `Api_common.messages_of_exceptions`: the texts (caught first)
pub fn messages_of_exceptions(e: &ewp::Errors) -> Vec<String> {
    let mut l = Vec::new();
    for c in ewp::get_caught_exception_list_to_ui(e).iter() {
        let mut o = String::new();
        pp_caught(&mut o, c);
        l.push(o);
    }
    for u in ewp::get_uncaught_exception_list_to_ui(e).iter() {
        let mut o = String::new();
        pp_uncaught(&mut o, u);
        l.push(o);
    }
    l
}

/// `message_of_uncaught_exception (build_uncaught_exception ~file_name
/// ~message Exit)`
pub fn uncaught_exit(file_name: &str, message: &str) -> String {
    let mut o = String::new();
    pp_uncaught(
        &mut o,
        &UncaughtException { file_name: Some(file_name.to_string()), message: Some(message.to_string()), alarm: Exn::Exit },
    );
    o
}
