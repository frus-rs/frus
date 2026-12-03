// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`LogInterceptor`]: what requests send and receive, written to the console.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use super::adapter::MaybeSendSync;
use super::data::RequestData;
use super::exception::DioException;
use super::interceptor::{
    done, ErrorInterceptorHandler, Interceptor, InterceptorFuture, RequestInterceptorHandler,
    ResponseInterceptorHandler,
};
use super::options::RequestOptions;
use super::response::Response;

#[cfg(not(web))]
type Print = Arc<dyn Fn(&str) + Send + Sync>;
#[cfg(web)]
type Print = Arc<dyn Fn(&str)>;

/// Writes each request, response and error to the console, line by line.
///
/// By default the lines go to the application's log at the `info` level (target `dio`),
/// which the console shows on every platform (logcat on Android, the browser's console on
/// the web), **in debug builds only**: a release build prints nothing unless
/// [`log_print`](LogInterceptor::log_print) says where to.
///
/// Add it **last**: the interceptors run in order, so what the ones after it change would
/// not be in the log.
///
/// ```
/// use frus_shell::dio::{Dio, LogInterceptor};
///
/// let mut dio = Dio::new();
/// dio.interceptors.push(
///     LogInterceptor::new()
///         .request_body(true)
///         .response_body(true)
///         .log_print(|line| eprintln!("{line}")),
/// );
/// ```
///
/// A request then logs:
///
/// ```text
/// *** Request ***
/// uri: https://api.example.com/v1/users?page=2
/// method: GET
/// responseType: Json
/// …
/// headers:
///  accept: application/json
///
/// *** Response ***
/// uri: https://api.example.com/v1/users?page=2
/// statusCode: 200
/// statusMessage: OK
/// headers:
///  content-type: application/json
/// Response Text:
/// [{"name":"Ada"}]
/// ```
#[derive(Clone)]
#[non_exhaustive]
pub struct LogInterceptor {
    /// Writes the request's options: method, response type, redirects, timeouts, extra.
    /// `true` by default.
    pub request: bool,
    /// Writes the request's address. `true` by default.
    pub request_url: bool,
    /// Writes the request's headers. `true` by default.
    pub request_header: bool,
    /// Writes the request's data. `false` by default.
    pub request_body: bool,
    /// Writes the response's address ([`Response::real_uri`]). `true` by default.
    pub response_url: bool,
    /// Writes the response's status, redirects and headers. `true` by default.
    pub response_header: bool,
    /// Writes the response's data. `false` by default.
    pub response_body: bool,
    /// Writes the errors. `true` by default.
    pub error: bool,
    print: Print,
}

impl Default for LogInterceptor {
    fn default() -> Self {
        Self {
            request: true,
            request_url: true,
            request_header: true,
            request_body: false,
            response_url: true,
            response_header: true,
            response_body: false,
            error: true,
            print: Arc::new(default_print),
        }
    }
}

/// The application's log, at `info`, in debug builds.
fn default_print(line: &str) {
    if cfg!(debug_assertions) {
        log::info!(target: "dio", "{line}");
    }
}

impl fmt::Debug for LogInterceptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LogInterceptor")
            .field("request", &self.request)
            .field("request_url", &self.request_url)
            .field("request_header", &self.request_header)
            .field("request_body", &self.request_body)
            .field("response_url", &self.response_url)
            .field("response_header", &self.response_header)
            .field("response_body", &self.response_body)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

macro_rules! switches {
    ($($name:ident),*) => {$(
        #[doc = concat!("Sets [`", stringify!($name), "`](LogInterceptor::", stringify!($name), ").")]
        pub fn $name(mut self, on: bool) -> Self {
            self.$name = on;
            self
        }
    )*};
}

impl LogInterceptor {
    /// The defaults, as each field documents them.
    pub fn new() -> Self {
        Self::default()
    }

    switches!(
        request,
        request_url,
        request_header,
        request_body,
        response_url,
        response_header,
        response_body,
        error
    );

    /// Where the lines go, one call per line: a file, a test's buffer, `eprintln!`. Unlike
    /// the default, it is called in release builds too.
    pub fn log_print(mut self, print: impl Fn(&str) + MaybeSendSync + 'static) -> Self {
        self.print = Arc::new(print);
        self
    }

    fn print(&self, line: &str) {
        (self.print)(line);
    }

    fn print_kv(&self, key: &str, value: impl fmt::Display) {
        self.print(&format!("{key}: {value}"));
    }

    fn print_all(&self, text: &str) {
        for line in text.split('\n') {
            self.print(line);
        }
    }

    fn print_request(&self, options: &RequestOptions) {
        if !self.request && !self.request_url && !self.request_header && !self.request_body {
            return;
        }
        if self.request_url {
            self.print("*** Request ***");
            self.print_kv("uri", options.uri());
        }
        if self.request {
            self.print_kv("method", &options.method);
            self.print_kv("responseType", format!("{:?}", options.response_type));
            self.print_kv("followRedirects", options.follow_redirects);
            self.print_kv("persistentConnection", options.persistent_connection);
            self.print_kv("connectTimeout", duration(options.connect_timeout));
            self.print_kv("sendTimeout", duration(options.send_timeout));
            self.print_kv("receiveTimeout", duration(options.receive_timeout));
            self.print_kv(
                "receiveDataWhenStatusError",
                options.receive_data_when_status_error,
            );
            self.print_kv("extra", format!("{:?}", options.extra));
        }
        if self.request_header {
            self.print("headers:");
            for (name, values) in options.headers.iter() {
                self.print_kv(&format!(" {name}"), values.join(", "));
            }
        }
        if self.request_body {
            self.print("data:");
            self.print_all(&request_data(options));
        }
        self.print("");
    }

    fn print_response(&self, response: &Response) {
        if !self.response_url && !self.response_header && !self.response_body {
            return;
        }
        if self.response_url {
            self.print("*** Response ***");
            self.print_kv("uri", response.real_uri());
        }
        if self.response_header {
            match response.status_code {
                Some(code) => self.print_kv("statusCode", code),
                None => self.print_kv("statusCode", "null"),
            }
            if let Some(message) = &response.status_message {
                self.print_kv("statusMessage", message);
            }
            if !response.redirects.is_empty() {
                let redirects: Vec<String> =
                    response.redirects.iter().map(|r| r.to_string()).collect();
                self.print_kv("redirects", format!("[{}]", redirects.join(", ")));
            }
            self.print("headers:");
            for (name, values) in response.headers.iter() {
                self.print_kv(&format!(" {name}"), values.join("\r\n\t"));
            }
        }
        if self.response_body {
            self.print("Response Text:");
            self.print_all(&response.to_string());
        }
        self.print("");
    }
}

fn duration(d: Option<Duration>) -> String {
    match d {
        Some(d) => format!("{d:?}"),
        None => "null".to_string(),
    }
}

/// The request's data as text: what is sent, bytes as their count.
fn request_data(options: &RequestOptions) -> String {
    match &options.data {
        None => "null".to_string(),
        Some(RequestData::Text(t)) => t.clone(),
        Some(RequestData::Bytes(b)) => format!("[{} bytes]", b.len()),
        Some(RequestData::Form(p)) => p.to_form_string(options.list_format),
        Some(RequestData::Multipart(form)) => {
            format!("[multipart/form-data, {} bytes]", form.content_length())
        }
        #[cfg(feature = "json")]
        Some(RequestData::Json(v)) => v.to_string(),
    }
}

impl Interceptor for LogInterceptor {
    fn on_request(
        &self,
        options: RequestOptions,
        handler: RequestInterceptorHandler,
    ) -> InterceptorFuture {
        self.print_request(&options);
        handler.next(options);
        done()
    }

    fn on_response(
        &self,
        response: Response,
        handler: ResponseInterceptorHandler,
    ) -> InterceptorFuture {
        self.print_response(&response);
        handler.next(response);
        done()
    }

    fn on_error(&self, error: DioException, handler: ErrorInterceptorHandler) -> InterceptorFuture {
        if self.error {
            self.print("*** DioException ***:");
            self.print_kv("uri", error.request_options.uri());
            self.print(&error.to_string());
            if let Some(response) = &error.response {
                self.print_response(response);
            }
            self.print("");
        }
        handler.next(error);
        done()
    }
}
