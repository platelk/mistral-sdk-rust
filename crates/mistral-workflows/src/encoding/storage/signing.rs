//! Request signing for the cloud blob-storage adapters: AWS Signature
//! Version 4 (S3) and the Azure Storage `SharedKey` scheme, plus the
//! date formats both need. Pure functions of their inputs so tests can
//! pin known-answer vectors; the adapters feed them `SystemTime::now()`.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::encoding::{EncodingError, hex_lower, quote_segment};

type HmacSha256 = Hmac<Sha256>;

/// HMAC-SHA256 of `data` under `key`.
fn hmac_sha256(key: &[u8], data: &[u8]) -> Result<Vec<u8>, EncodingError> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(key)
        .map_err(|e| EncodingError::Config(format!("hmac key rejected: {e}")))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

/// Seconds since the Unix epoch; times before 1970 clamp to 0.
pub(crate) fn unix_secs(now: SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Days since 1970-01-01 to a civil `(year, month, day)`
/// (Howard Hinnant's `civil_from_days`).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097).cast_unsigned();
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe.cast_signed() + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The AWS pair `(amz_datetime, date_stamp)` — `yyyymmddThhmmssZ` and
/// `yyyymmdd` — for a Unix timestamp.
pub(crate) fn amz_dates(secs: u64) -> (String, String) {
    let days = i64::try_from(secs / 86_400).unwrap_or(i64::MAX);
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    let date_stamp = format!("{y:04}{m:02}{d:02}");
    let amz = format!(
        "{date_stamp}T{:02}{:02}{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    );
    (amz, date_stamp)
}

/// An RFC 1123 GMT date (`Sun, 06 Nov 1994 08:49:37 GMT`), as Azure's
/// `x-ms-date` header wants, for a Unix timestamp.
pub(crate) fn rfc1123_gmt(secs: u64) -> String {
    // 1970-01-01 was a Thursday.
    const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = i64::try_from(secs / 86_400).unwrap_or(i64::MAX);
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    let weekday = WEEKDAYS[usize::try_from((days % 7 + 7) % 7).unwrap_or(0)];
    format!(
        "{weekday}, {d:02} {} {y:04} {:02}:{:02}:{:02} GMT",
        MONTHS[(m - 1) as usize],
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// The inputs of one AWS Signature Version 4 signing.
pub(crate) struct SigV4Params<'a> {
    /// The HTTP method (`GET`, `PUT`, …).
    pub method: &'a str,
    /// The percent-encoded request path, starting with `/`.
    pub uri_path: &'a str,
    /// The raw query pairs; encoded and sorted here.
    pub query: &'a [(String, String)],
    /// The headers to sign, names already lowercased (`host` included).
    pub headers: Vec<(String, String)>,
    /// The lowercase hex SHA-256 of the payload.
    pub payload_hash: String,
    /// The region (`us-east-1`, …) and service (`s3`, `iam`, …).
    pub region: &'a str,
    /// The service name.
    pub service: &'a str,
    /// The access key id and secret access key.
    pub access_key: &'a str,
    /// The secret access key.
    pub secret_key: &'a str,
    /// `yyyymmddThhmmssZ`.
    pub amz_datetime: &'a str,
    /// `yyyymmdd`.
    pub date_stamp: &'a str,
}

/// Builds the `Authorization` header value of an AWS Signature Version 4 request.
///
/// # Errors
///
/// [`EncodingError::Config`] when the HMAC key is rejected (never for
/// HMAC, which accepts any key length).
pub(crate) fn sigv4_authorization(p: &SigV4Params) -> Result<String, EncodingError> {
    let mut query: Vec<(String, String)> = p
        .query
        .iter()
        .map(|(k, v)| (quote_segment(k), quote_segment(v)))
        .collect();
    query.sort();
    let mut canonical_query = String::new();
    for (i, (k, v)) in query.iter().enumerate() {
        if i > 0 {
            canonical_query.push('&');
        }
        canonical_query.push_str(k);
        canonical_query.push('=');
        canonical_query.push_str(v);
    }
    let mut headers = p.headers.clone();
    headers.sort_by(|a, b| a.0.cmp(&b.0));
    let mut canonical_headers = String::new();
    for (k, v) in &headers {
        canonical_headers.push_str(k);
        canonical_headers.push(':');
        canonical_headers.push_str(v.trim());
        canonical_headers.push('\n');
    }
    let signed_headers = headers
        .iter()
        .map(|(k, _)| k.as_str())
        .collect::<Vec<_>>()
        .join(";");
    let canonical_request = format!(
        "{}\n{}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{}",
        p.method, p.uri_path, p.payload_hash
    );
    let scope = format!("{}/{}/{}/aws4_request", p.date_stamp, p.region, p.service);
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{scope}\n{}",
        p.amz_datetime,
        hex_lower(&Sha256::digest(canonical_request.as_bytes()))
    );
    let k_date = hmac_sha256(
        format!("AWS4{}", p.secret_key).as_bytes(),
        p.date_stamp.as_bytes(),
    )?;
    let k_region = hmac_sha256(&k_date, p.region.as_bytes())?;
    let k_service = hmac_sha256(&k_region, p.service.as_bytes())?;
    let k_signing = hmac_sha256(&k_service, b"aws4_request")?;
    let signature = hex_lower(&hmac_sha256(&k_signing, string_to_sign.as_bytes())?);
    Ok(format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        p.access_key
    ))
}

/// The Azure Storage `SharedKey` string-to-sign for one request: the
/// verb, the standard content headers (empty when unset, content
/// length empty when zero), the sorted `x-ms-*` headers and the
/// canonicalized resource `/{account}{path}`.
#[must_use]
pub(crate) fn azure_string_to_sign(
    method: &str,
    content_length: u64,
    content_type: &str,
    x_ms_headers: &[(String, String)],
    account: &str,
    resource_path: &str,
) -> String {
    let content_length = if content_length == 0 {
        String::new()
    } else {
        content_length.to_string()
    };
    let mut out = format!("{method}\n\n\n{content_length}\n\n{content_type}\n\n\n\n\n\n\n");
    for (name, value) in x_ms_headers {
        out.push_str(name);
        out.push(':');
        out.push_str(value.trim());
        out.push('\n');
    }
    out.push('/');
    out.push_str(account);
    out.push_str(resource_path);
    out
}

/// The `Authorization` header value of an Azure `SharedKey` request:
/// `SharedKey {account}:{base64(hmac-sha256(account_key, string_to_sign))}`.
///
/// # Errors
///
/// [`EncodingError::Config`] when the account key is not valid base64
/// or the HMAC key is rejected.
pub(crate) fn azure_shared_key_authorization(
    account: &str,
    account_key_b64: &str,
    string_to_sign: &str,
) -> Result<String, EncodingError> {
    let key = B64
        .decode(account_key_b64.trim())
        .map_err(|e| EncodingError::Config(format!("azure account key is not base64: {e}")))?;
    let signature = B64.encode(hmac_sha256(&key, string_to_sign.as_bytes())?);
    Ok(format!("SharedKey {account}:{signature}"))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "tests pin known-answer signing vectors"
)]
mod tests {
    use super::*;

    #[test]
    fn amz_dates_known_values() {
        // 1994-11-06 08:49:37 UTC = 784111777.
        let (amz, stamp) = amz_dates(784_111_777);
        assert_eq!(amz, "19941106T084937Z");
        assert_eq!(stamp, "19941106");
        assert_eq!(rfc1123_gmt(784_111_777), "Sun, 06 Nov 1994 08:49:37 GMT");
        // Epoch itself: Thursday 1970-01-01 00:00:00.
        assert_eq!(amz_dates(0).0, "19700101T000000Z");
        assert_eq!(rfc1123_gmt(0), "Thu, 01 Jan 1970 00:00:00 GMT");
    }

    #[test]
    fn sigv4_aws_documented_vector() {
        // The IAM ListUsers example from the AWS SigV4 documentation.
        let params = SigV4Params {
            method: "GET",
            uri_path: "/",
            query: &[
                ("Action".to_owned(), "ListUsers".to_owned()),
                ("Version".to_owned(), "2010-05-08".to_owned()),
            ],
            headers: vec![
                (
                    "content-type".to_owned(),
                    "application/x-www-form-urlencoded; charset=utf-8".to_owned(),
                ),
                ("host".to_owned(), "iam.amazonaws.com".to_owned()),
                ("x-amz-date".to_owned(), "20150830T123600Z".to_owned()),
            ],
            payload_hash: hex_lower(&Sha256::digest(b"")),
            region: "us-east-1",
            service: "iam",
            access_key: "AKIDEXAMPLE",
            secret_key: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
            amz_datetime: "20150830T123600Z",
            date_stamp: "20150830",
        };
        let auth = sigv4_authorization(&params).unwrap();
        assert_eq!(
            auth,
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/iam/aws4_request, \
             SignedHeaders=content-type;host;x-amz-date, \
             Signature=5d672d79c15b13162d9279b0855cfba6789a8edb4c82c400e06b5924a6f2b5d7"
        );
    }

    #[test]
    fn azure_string_to_sign_layout() {
        let s = azure_string_to_sign(
            "PUT",
            11,
            "application/octet-stream",
            &[
                ("x-ms-blob-type".to_owned(), "BlockBlob".to_owned()),
                (
                    "x-ms-date".to_owned(),
                    "Sun, 06 Nov 1994 08:49:37 GMT".to_owned(),
                ),
                ("x-ms-version".to_owned(), "2020-12-06".to_owned()),
            ],
            "devstoreaccount1",
            "/container/prefix/key",
        );
        assert_eq!(
            s,
            "PUT\n\n\n11\n\napplication/octet-stream\n\n\n\n\n\n\n\
             x-ms-blob-type:BlockBlob\nx-ms-date:Sun, 06 Nov 1994 08:49:37 GMT\n\
             x-ms-version:2020-12-06\n\
             /devstoreaccount1/container/prefix/key"
        );
        // Zero content length renders as an empty field.
        let s = azure_string_to_sign("GET", 0, "", &[], "a", "/c/k");
        assert_eq!(s, "GET\n\n\n\n\n\n\n\n\n\n\n\n/a/c/k");
    }
}
