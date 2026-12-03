//! The mapping from `DioException` to the user-facing `ApiError`.

use dio::common::api::ApiError;
use frus::dio::{DioException, DioExceptionType, RequestOptions};

fn ex(kind: DioExceptionType) -> DioException {
    DioException::new(RequestOptions::new("https://httpbin.org/get")).with_kind(kind)
}

#[test]
fn transport_errors_map_to_user_words() {
    assert_eq!(
        ApiError::from(ex(DioExceptionType::ConnectionError)),
        ApiError::Offline
    );
    assert_eq!(
        ApiError::from(ex(DioExceptionType::ConnectionTimeout)),
        ApiError::Timeout
    );
    assert_eq!(
        ApiError::from(ex(DioExceptionType::SendTimeout)),
        ApiError::Timeout
    );
    assert_eq!(
        ApiError::from(ex(DioExceptionType::ReceiveTimeout)),
        ApiError::Timeout
    );
    assert_eq!(
        ApiError::from(ex(DioExceptionType::BadCertificate)),
        ApiError::Security
    );
    assert_eq!(
        ApiError::from(ex(DioExceptionType::Cancel)),
        ApiError::Cancelled
    );
}

#[test]
fn an_unknown_error_keeps_its_message() {
    let error = ex(DioExceptionType::Unknown).with_message("the body is not valid JSON");
    assert_eq!(
        ApiError::from(error),
        ApiError::Unknown("the body is not valid JSON".to_string())
    );
}

#[test]
fn every_error_has_a_title_and_a_message() {
    let errors = [
        ApiError::Offline,
        ApiError::Timeout,
        ApiError::Security,
        ApiError::NotFound,
        ApiError::Server(503),
        ApiError::Status(418),
        ApiError::Cancelled,
        ApiError::Decode("x".to_string()),
        ApiError::Unknown("y".to_string()),
    ];
    for error in errors {
        assert!(!error.title().is_empty());
        assert!(!error.message().is_empty());
    }
}
