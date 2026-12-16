//! 项目进度卡：只测三件会被后续改动破坏的事 —— 解析容错、注入预算、追加不毁别的段。

use super::*;

fn temp_ws(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "real_cog_test_{tag}_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn 首次写入生成骨架且四段齐全() {
    let ws = temp_ws("skeleton");
    record_round(ws.to_str().unwrap(), "把右侧栏集成回主界面", 12, Some("9f3c2ab")).unwrap();
    let text = read(ws.to_str().unwrap()).expect("文件应存在");
    for h in [H_STAGE, H_RECENT, H_NEXT, H_RULES] {
        assert!(text.contains(&format!("## {h}")), "缺段：{h}\n{text}");
    }
    assert!(text.contains("把右侧栏集成回主界面"));
    assert!(text.contains("改 12 个文件"));
    assert!(text.contains("9f3c2ab"));
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 追加不覆盖人写的三段() {
    let ws = temp_ws("keep");
    let p = path_of(ws.to_str().unwrap());
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let hand = "# 项目进度（交接班）\n\n## 现在到哪一步\n\nM3 结果区内嵌\n\n\
                ## 最近做完\n\n## 接下来\n\n- 网页卡自适应宽度\n\n\
                ## 规矩与坑\n\n- 生成物别写进项目\n";
    std::fs::write(&p, hand).unwrap();

    record_round(ws.to_str().unwrap(), "修模型三处不一致", 4, None).unwrap();
    let text = read(ws.to_str().unwrap()).unwrap();
    assert!(text.contains("M3 结果区内嵌"), "手写的阶段被弄丢了：\n{text}");
    assert!(text.contains("网页卡自适应宽度"));
    assert!(text.contains("生成物别写进项目"));
    assert!(text.contains("修模型三处不一致"));
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 最近做完只留最近六条且新的在前() {
    let ws = temp_ws("trim");
    for i in 1..=8 {
        record_round(ws.to_str().unwrap(), &format!("第{i}件事"), i, None).unwrap();
    }
    let (_, secs) = split_sections(&read(ws.to_str().unwrap()).unwrap());
    let recent = sec(&secs, H_RECENT).cloned().unwrap_or_default();
    let items = items_of(&recent);
    assert_eq!(items.len(), RECENT_MAX, "条数应被截到 {RECENT_MAX}：{items:?}");
    assert!(items[0].contains("第8件事"), "最新的应在最前：{items:?}");
    assert!(!items.iter().any(|l| l.contains("第1件事")), "最旧的应被挤掉：{items:?}");
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 注入块不含占位括号且带文件路径() {
    let ws = temp_ws("inject");
    record_round(ws.to_str().unwrap(), "把网页卡做出来", 3, None).unwrap();
    let block = render_for_prompt(ws.to_str().unwrap(), INJECT_CHARS);
    assert!(block.contains("【项目进度】"));
    assert!(block.contains("把网页卡做出来"));
    assert!(!block.contains("（一句话：现在处于哪个阶段）"), "占位说明不该进上下文：\n{block}");
    assert!(!block.contains("（接下来要做的一两件事）"));
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 文件不存在时注入为空串() {
    let ws = temp_ws("missing");
    assert!(render_for_prompt(ws.to_str().unwrap(), INJECT_CHARS).is_empty());
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 超预算时只留现在与一条接下来() {
    let ws = temp_ws("budget");
    let p = path_of(ws.to_str().unwrap());
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let long = "很长的阶段描述".repeat(40);
    std::fs::write(
        &p,
        format!("## {H_STAGE}\n\n{long}\n\n## {H_NEXT}\n\n- 第一件\n- 第二件\n"),
    )
    .unwrap();
    let block = render_for_prompt(ws.to_str().unwrap(), 160);
    assert!(block.chars().count() <= 200, "预算未生效：{}", block.chars().count());
    assert!(block.contains("接下来：第一件"));
    assert!(!block.contains("第二件"), "超预算时不该带第二条：\n{block}");
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 重复请求不重复记账() {
    let ws = temp_ws("dup");
    record_round(ws.to_str().unwrap(), "同一句话", 1, None).unwrap();
    record_round(ws.to_str().unwrap(), "同一句话", 1, None).unwrap();
    let (_, secs) = split_sections(&read(ws.to_str().unwrap()).unwrap());
    let items = items_of(&sec(&secs, H_RECENT).cloned().unwrap_or_default());
    assert_eq!(items.len(), 1, "同一时刻同请求应去重：{items:?}");
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn ensure_建骨架且幂等() {
    let ws = temp_ws("ensure");
    let p = ensure(ws.to_str().unwrap()).unwrap();
    assert!(p.exists());
    let first = std::fs::read_to_string(&p).unwrap();
    // 手写点东西，再 ensure 不该覆盖
    std::fs::write(&p, "# 项目进度（交接班）\n\n## 现在到哪一步\n\n人写的\n").unwrap();
    ensure(ws.to_str().unwrap()).unwrap();
    let second = std::fs::read_to_string(&p).unwrap();
    assert!(second.contains("人写的"), "ensure 不得覆盖已有内容");
    assert_ne!(first, second);
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 面板保存不会动自动追加段() {
    let ws = temp_ws("panel");
    record_round(ws.to_str().unwrap(), "把项目页做出来", 5, Some("b6c948c")).unwrap();
    let before = view(ws.to_str().unwrap());
    assert_eq!(before.recent.len(), 1);

    update_sections(
        ws.to_str().unwrap(),
        Some("M3 收尾"),
        Some(&["补过期标记".to_string()]),
        Some(&["生成物别写进项目".to_string()]),
    )
    .unwrap();

    let after = view(ws.to_str().unwrap());
    assert_eq!(after.stage, "M3 收尾");
    assert_eq!(after.next, vec!["补过期标记".to_string()]);
    assert_eq!(after.rules, vec!["生成物别写进项目".to_string()]);
    assert_eq!(after.recent, before.recent, "最近做完必须原样保留");
}

#[test]
fn 保存时超长条目被裁剪并去空行() {
    let ws = temp_ws("clip");
    let long = "很长的规矩".repeat(40);
    update_sections(
        ws.to_str().unwrap(),
        Some(&long),
        Some(&["".to_string(), "第二件事".to_string(), "  ".to_string()]),
        None,
    )
    .unwrap();
    let v = view(ws.to_str().unwrap());
    assert!(v.stage.chars().count() <= LINE_MAX, "阶段应被裁到 {LINE_MAX}：{}", v.stage.chars().count());
    assert_eq!(v.next, vec!["第二件事".to_string()], "空行应被丢掉");
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 引用文件改过会标过期_确认后清掉() {
    let ws = temp_ws("stale");
    std::fs::create_dir_all(ws.join("src")).unwrap();
    std::fs::write(ws.join("src").join("a.rs"), "fn a() {}").unwrap();

    update_sections(
        ws.to_str().unwrap(),
        Some("M2 记忆域"),
        None,
        Some(&["改 src/a.rs 之前先读 src/a.rs 的测试".to_string()]),
    )
    .unwrap();
    assert!(staleness(ws.to_str().unwrap()).is_empty(), "刚写完不该过期");

    // 改一行代码 → 引用它的条目应被标记
    std::fs::write(ws.join("src").join("a.rs"), "fn a() { /* changed */ }").unwrap();
    let st = staleness(ws.to_str().unwrap());
    assert_eq!(st.len(), 1, "应正好一条过期：{st:?}");
    assert_eq!(st[0].reason, "changed");
    assert!(st[0].text.contains("src/a.rs"));

    // 改别的段（阶段）不该把过期标记顺手清掉
    update_sections(ws.to_str().unwrap(), Some("M3"), None, None).unwrap();
    assert_eq!(staleness(ws.to_str().unwrap()).len(), 1, "保存别的段不能清掉过期标记");

    // 显式确认 → 清空
    refresh_baseline(ws.to_str().unwrap(), true).unwrap();
    assert!(staleness(ws.to_str().unwrap()).is_empty());
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 引用文件被删标不存在() {
    let ws = temp_ws("gone");
    std::fs::create_dir_all(ws.join("src")).unwrap();
    std::fs::write(ws.join("src").join("b.rs"), "x").unwrap();
    update_sections(ws.to_str().unwrap(), None, None, Some(&["先看 src/b.rs".to_string()])).unwrap();
    std::fs::remove_file(ws.join("src").join("b.rs")).unwrap();
    let st = staleness(ws.to_str().unwrap());
    assert_eq!(st.len(), 1);
    assert_eq!(st[0].reason, "missing");
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 没引用文件的条目不会误报过期() {
    let ws = temp_ws("noref");
    update_sections(
        ws.to_str().unwrap(),
        Some("M1：只有描述"),
        Some(&["补测试".to_string()]),
        Some(&["产物别写进仓库".to_string()]),
    )
    .unwrap();
    assert!(staleness(ws.to_str().unwrap()).is_empty());
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn 注入块带过期提醒() {
    let ws = temp_ws("staleinject");
    std::fs::create_dir_all(ws.join("src")).unwrap();
    std::fs::write(ws.join("src").join("c.rs"), "v1").unwrap();
    update_sections(ws.to_str().unwrap(), None, None, Some(&["改 src/c.rs 前先备份".to_string()])).unwrap();
    std::fs::write(ws.join("src").join("c.rs"), "v2").unwrap();
    let block = render_for_prompt(ws.to_str().unwrap(), INJECT_CHARS);
    assert!(block.contains("可能过期"), "注入应带过期提醒：\n{block}");
    let _ = std::fs::remove_dir_all(&ws);
}
