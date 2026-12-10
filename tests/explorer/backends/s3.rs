use super::*;

fn target(endpoint: &str, region: &str, bucket: &str) -> S3Target {
    S3Target {
        endpoint: endpoint.to_string(),
        region: region.to_string(),
        bucket: bucket.to_string(),
        access_key: "AKIAEXAMPLE".to_string(),
        secret_key: SecretString::from("secret"),
        path_style: false,
    }
}

#[test]
fn a_fixed_bucket_maps_every_path_into_it() {
    assert_eq!(
        locate(Some("logs"), "/"),
        Some(Location {
            bucket: "logs".into(),
            key: String::new()
        })
    );
    assert_eq!(
        locate(Some("logs"), "/2026/12/"),
        Some(Location {
            bucket: "logs".into(),
            key: "2026/12".into()
        })
    );
}

#[test]
fn without_a_bucket_the_first_segment_names_it() {
    assert_eq!(locate(None, "/"), None);
    assert_eq!(locate(None, ""), None);
    assert_eq!(
        locate(None, "/media"),
        Some(Location {
            bucket: "media".into(),
            key: String::new()
        })
    );
    assert_eq!(
        locate(None, "/media/img/cat.png"),
        Some(Location {
            bucket: "media".into(),
            key: "img/cat.png".into()
        })
    );
}

#[test]
fn locations_build_prefixes_and_children() {
    let root = locate(Some("b"), "/").unwrap();
    assert_eq!(root.prefix(), "");
    assert_eq!(root.child("a.txt"), "a.txt");

    let dir = locate(Some("b"), "/docs/2026").unwrap();
    assert_eq!(dir.prefix(), "docs/2026/");
    assert_eq!(dir.child("a.txt"), "docs/2026/a.txt");
}

#[test]
fn endpoints_get_a_scheme_and_lose_trailing_slashes() {
    assert_eq!(
        normalize_endpoint("minio.local:9000"),
        "https://minio.local:9000"
    );
    assert_eq!(
        normalize_endpoint("http://127.0.0.1:9000/"),
        "http://127.0.0.1:9000"
    );
    assert_eq!(
        endpoint_host("https://acc.r2.cloudflarestorage.com/"),
        "acc.r2.cloudflarestorage.com"
    );
}

#[test]
fn aws_regions_resolve_to_their_regional_endpoint() {
    assert_eq!(
        target("", "eu-west-3", "").region(),
        Region::Custom {
            region: "eu-west-3".into(),
            endpoint: "https://s3.eu-west-3.amazonaws.com".into()
        }
    );
    assert_eq!(
        target("", "  ", "").region(),
        Region::Custom {
            region: "us-east-1".into(),
            endpoint: "https://s3.us-east-1.amazonaws.com".into()
        }
    );
    assert_eq!(
        target("minio.lan:9000", "", "").region(),
        Region::Custom {
            region: "us-east-1".into(),
            endpoint: "https://minio.lan:9000".into()
        }
    );
}

#[test]
fn labels_name_the_bucket_and_where_it_lives() {
    assert_eq!(
        target("", "eu-west-3", "logs").label(),
        "s3://logs · eu-west-3"
    );
    assert_eq!(target("", "", "").label(), "S3 · us-east-1");
    assert_eq!(
        target("https://minio.lan:9000", "", "").summary(),
        "All buckets · minio.lan:9000"
    );
}

#[test]
fn missing_keys_are_rejected_before_any_request() {
    let mut missing = target("", "", "");
    missing.access_key = " ".into();
    assert!(Store::new(missing).is_err());
    assert!(Store::new(target("", "", "")).is_ok());
}

#[test]
fn copy_sources_are_percent_encoded_except_slashes() {
    assert_eq!(
        encode_copy_source("a/b c/é+x.txt"),
        "a/b%20c/%C3%A9%2Bx.txt"
    );
    assert_eq!(encode_copy_source("plain-name_1.~"), "plain-name_1.~");
}

#[test]
fn error_bodies_are_reduced_to_their_message() {
    let body = "<?xml version=\"1.0\"?><Error><Code>NoSuchBucket</Code>\
                <Message>The specified bucket does not exist</Message></Error>";
    assert_eq!(
        describe(S3Error::HttpFailWithBody(404, body.into())).to_string(),
        "The specified bucket does not exist (HTTP 404)"
    );
    assert_eq!(
        describe(S3Error::HttpFailWithBody(403, String::new())).to_string(),
        "access denied (HTTP 403)"
    );
    assert!(is_not_found(&S3Error::HttpFailWithBody(404, String::new())));
    assert!(!is_not_found(&S3Error::HttpFailWithBody(
        500,
        String::new()
    )));
}

#[test]
fn timestamps_parse_from_rfc3339() {
    assert_eq!(
        parse_timestamp("2026-12-01T09:00:00.000Z"),
        Some(1_796_115_600)
    );
    assert_eq!(parse_timestamp("not a date"), None);
}

#[test]
fn only_leaf_folders_without_files_get_a_marker() {
    let dirs = vec![
        "/up".to_string(),
        "/up/full".to_string(),
        "/up/empty".to_string(),
        "/up/parent".to_string(),
        "/up/parent/child".to_string(),
    ];
    let files = ["/up/full/a.txt", "/up/top.txt"];
    let markers: Vec<&String> = empty_dirs(&dirs, files.iter().copied()).collect();
    assert_eq!(markers, ["/up/empty", "/up/parent/child"]);
}

#[test]
fn downloaded_keys_stay_inside_the_target_folder() {
    let root = Path::new("/tmp/dl");
    assert_eq!(
        local_destination(root, "a/b.txt"),
        Some(PathBuf::from("/tmp/dl/a/b.txt"))
    );
    assert_eq!(
        local_destination(root, "a//b/"),
        Some(PathBuf::from("/tmp/dl/a/b"))
    );
    assert_eq!(local_destination(root, "../escape"), None);
    assert_eq!(local_destination(root, "a/./b"), None);
}
