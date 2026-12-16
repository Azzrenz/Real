//! design_lint 确定性门测试：数值必须算得准、分级必须稳定
use super::*;

#[test]
fn critique_rubric_is_delivered_on_demand() {
    // 全文必须真的随工具走，且不是空壳：否则渐进披露就退化成"只有摘要"
    assert!(DESIGN_RUBRIC.contains("3 秒识别"));
    assert!(DESIGN_RUBRIC.contains("反例库"));
    assert!(DESIGN_RUBRIC.contains("design_lint"));
    assert!(DESIGN_RUBRIC.chars().count() > 1000, "rubric 全文应完整嵌入");
}

#[test]
fn contrast_matches_wcag_reference_values() {
    let r = contrast_ratio("#000000", "#ffffff").unwrap();
    assert!((r - 21.0).abs() < 0.05, "黑白对比应为 21:1，实测 {r}");
    let mid = contrast_ratio("#777777", "#ffffff").unwrap();
    assert!((mid - 4.48).abs() < 0.1, "#777 on white 约 4.48:1，实测 {mid}");
    assert_eq!(contrast_ratio("#fff", "#000"), contrast_ratio("#ffffff", "#000000"));
    assert!(contrast_ratio("not-a-color", "#fff").is_none());
}

#[test]
fn lint_text_flags_magic_spacing_and_missing_focus() {
    let css = r#"
.card { padding: 13px; margin: 24px; }
button.primary { height: 30px; outline: none; color: #777777; background: #ffffff; }
"#;
    let mut fonts = HashSet::new();
    let f = lint_text(css, Path::new("D:/proj/app.css"), &mut fonts);
    let rules: Vec<&str> = f.iter().map(|x| x.rule).collect();
    assert!(rules.contains(&"space-use-a-scale"), "13px 必须越界：{rules:?}");
    assert!(rules.contains(&"resp-touch-target-size"), "30px 按钮必须报：{rules:?}");
    assert!(rules.contains(&"state-focus-visible"), "outline:none 必须报：{rules:?}");
    assert!(rules.contains(&"color-meet-contrast"), "4.48:1 低于 4.5 必须报：{rules:?}");
    assert!(f.iter().all(|x| !x.fix.is_empty()), "每条都要给具体改法");
    // 24px 在阶梯内，不该被误报
    assert!(f.iter().filter(|x| x.rule == "space-use-a-scale").count() == 1);
}

#[test]
fn scale_and_token_files_are_exempt() {
    let css = ".card { padding: 16px; gap: 32px; }\n";
    let mut fonts = HashSet::new();
    let f = lint_text(css, Path::new("D:/proj/theme.css"), &mut fonts);
    assert!(f.iter().all(|x| x.rule != "space-use-a-scale"), "合规间距不该报：{f:?}");
    let token = ":root { --color-primary: #3b82f6; }\n";
    let f2 = lint_text(token, Path::new("D:/proj/tokens.css"), &mut fonts);
    assert!(f2.iter().all(|x| x.rule != "color-use-tokens"), "token 定义文件放行：{f2:?}");
}

#[test]
fn lint_path_produces_severity_ranked_report() {
    let dir = std::env::temp_dir().join(format!("design_lint_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("bad.css");
    std::fs::write(&file, "p { color: lorem ipsum; }\n.x { padding: 13px; transition: all 600ms !important; }\n").unwrap();
    let v = lint_path(&file, 40).unwrap();
    assert_eq!(v["verdict"], "blocking");
    assert!(v["counts"]["blocking"].as_u64().unwrap() >= 1);
    assert!(v["findings"].as_array().unwrap().iter().any(|x| x["rule"] == "content-realism"));
    assert!(v["findings"].as_array().unwrap().iter().any(|x| x["rule"] == "motion-under-300ms"));
    assert_eq!(v["top3"].as_array().unwrap().len(), 3.min(v["findings"].as_array().unwrap().len()));
    let first = v["findings"].as_array().unwrap().first().unwrap();
    assert_eq!(first["severity"], "blocking", "最严重的必须排最前");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn type_scale_cap_reported_across_files() {
    let dir = std::env::temp_dir().join(format!("design_lint_scale_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    for i in 0..9 {
        std::fs::write(dir.join(format!("s{i}.css")), format!(".a{i} {{ font-size: {}px; }}", 10 + i)).unwrap();
    }
    let v = lint_path(&dir, 50).unwrap();
    assert!(v["findings"].as_array().unwrap().iter().any(|x| x["rule"] == "type-modular-scale"),
            "9 种字号必须报字阶失控：{v}");
    let _ = std::fs::remove_dir_all(&dir);
}
