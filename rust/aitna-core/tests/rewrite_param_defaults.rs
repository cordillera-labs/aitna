//! LOCK IN writes new param defaults through parsed spans, not text matching.
use aitna_core::rewrite::rewrite_request;
use serde_json::json;

#[test]
fn rewrites_multiple_defaults_without_changing_domains_comments_or_other_shapes() {
    let source = r#"first = shape {
  param teeth: count in <12, 16, 20> = 16  # retain this comment
  param height: distance in 0.9..1.7 = 1.35
  param ribs: count in 2..24
}
second = shape {
  param teeth: count in <12, 16, 20> = 12
}"#;
    let edited = rewrite_request(source, "rewrite_param_defaults", &json!({
        "shape":"first", "values":{"teeth":20, "height":1.47, "ribs":8}
    })).unwrap();
    let new_source = edited["source"].as_str().unwrap();
    assert!(new_source.contains("param teeth: count in <12, 16, 20> = 20  # retain this comment"));
    assert!(new_source.contains("param height: distance in 0.9..1.7 = 1.47"));
    assert!(new_source.contains("param ribs: count in 2..24 = 8"));
    assert!(new_source.contains("second = shape {\n  param teeth: count in <12, 16, 20> = 12"));
    aitna_core::parser::parse(new_source).expect("LOCK IN output parses");
}

#[test]
fn replaces_expression_defaults_atomically_and_preserves_prefixes() {
    let source = r#"thing = shape {
  param width: distance in 0..10 = 1 + 2
  param height: distance in 0..10 = 4
}"#;
    let edited = rewrite_request(source, "rewrite_param_defaults", &json!({
        "shape":"thing", "values":{"width":3.125, "height":7.75}
    })).unwrap();
    let text = edited["source"].as_str().unwrap();
    assert!(text.contains("param width: distance in 0..10 = 3.125"));
    assert!(text.contains("param height: distance in 0..10 = 7.75"));
    assert!(!text.contains("1 + 2"));
    aitna_core::parser::parse(text).expect("committed text parses");
}

#[test]
fn refuses_missing_shape_missing_param_and_nonfinite_values() {
    let source = "thing = shape {\n  param width: distance in 0..10 = 2\n}";
    for (request, fragment) in [
        (json!({"shape":"missing","values":{"width":2}}), "not found"),
        (json!({"shape":"thing","values":{"unknown":2}}), "not declared"),
        (json!({"shape":"thing","values":{"width":"NaN"}}), "finite numeric"),
        (json!({"shape":"thing","values":{}}), "at least one"),
    ] {
        let error = rewrite_request(source, "rewrite_param_defaults", &request)
            .expect_err("invalid LOCK IN must refuse");
        assert!(error.contains(fragment), "{fragment}: {error}");
    }
}
