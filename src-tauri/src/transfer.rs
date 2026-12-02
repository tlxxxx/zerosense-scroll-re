use super::*;
use std::{path::Path, time::{SystemTime, UNIX_EPOCH}};

pub(super) fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }
fn snapshot_dir(dir: &Path, session: &Session) -> PathBuf { dir.join("snapshots").join(&session.account_id) }
fn snapshot_names(dir: &Path, session: &Session) -> Result<Vec<String>, String> {
    let folder = snapshot_dir(dir, session);
    if !folder.exists() { return Ok(vec![]); }
    let mut names: Vec<String> = fs::read_dir(folder).map_err(|_| "无法读取快照目录")?
        .filter_map(Result::ok).filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".vault.bak")).collect();
    names.sort(); names.reverse(); Ok(names)
}
pub(super) fn create_snapshot(dir: &PathBuf, session: &Session) -> Result<String, String> {
    let folder = snapshot_dir(dir, session);
    fs::create_dir_all(&folder).map_err(|_| "无法创建快照目录")?;
    let sealed = fs::read(vault_path(dir, &session.account_id)).map_err(|_| "无法读取文库")?;
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let name = format!("{:020}-{:09}-{}.vault.bak", timestamp.as_secs(), timestamp.subsec_nanos(), uuid());
    atomic_write(&folder.join(&name), &sealed)?;
    for old in snapshot_names(dir, session)?.iter().skip(20) {
        fs::remove_file(folder.join(old)).map_err(|_| "无法清理过期快照")?;
    }
    Ok(name)
}
pub(super) fn load(dir: &PathBuf, session: &Session) -> Result<Value, String> {
    let bytes = fs::read(vault_path(dir, &session.account_id)).map_err(|_| "文库不可用")?;
    let plain = Zeroizing::new(decrypt(session.key.as_ref().ok_or("请先登录")?, &aad(&session.account_id), &bytes)?);
    let data: Value = serde_json::from_slice(&plain).map_err(|_| "文库格式损坏")?;
    validate_data(&data)?; Ok(data)
}
pub(super) fn store(dir: &PathBuf, session: &Session, data: &Value) -> Result<(), String> {
    validate_data(data)?;
    let plain = Zeroizing::new(serde_json::to_vec(data).map_err(|_| "文库格式无效")?);
    if plain.len() > MAX_VAULT_BYTES { return Err("文库超过 64 MiB".into()); }
    atomic_write(&vault_path(dir, &session.account_id), &encrypt(session.key.as_ref().ok_or("请先登录")?, &aad(&session.account_id), &plain)?)
}
#[tauri::command]
pub fn snapshot_create(app: tauri::AppHandle, state: tauri::State<AppState>, account_id: String, session_token: String) -> Result<String, String> {
    let active = state.0.lock().map_err(|_| "账户状态不可用")?;
    let session = active.as_ref().ok_or("请先登录")?; verify_session(session, &account_id, &session_token)?;
    create_snapshot(&data_dir(&app)?, session)
}
#[tauri::command]
pub fn snapshot_list(app: tauri::AppHandle, state: tauri::State<AppState>, account_id: String, session_token: String) -> Result<Vec<String>, String> {
    let active = state.0.lock().map_err(|_| "账户状态不可用")?;
    let session = active.as_ref().ok_or("请先登录")?; verify_session(session, &account_id, &session_token)?;
    snapshot_names(&data_dir(&app)?, session)
}
#[tauri::command]
pub fn snapshot_restore(app: tauri::AppHandle, state: tauri::State<AppState>, account_id: String, session_token: String, name: String) -> Result<(), String> {
    let active = state.0.lock().map_err(|_| "账户状态不可用")?;
    let session = active.as_ref().ok_or("请先登录")?; verify_session(session, &account_id, &session_token)?;
    restore_snapshot(&data_dir(&app)?, session, &name)
}
fn restore_snapshot(dir: &PathBuf, session: &Session, name: &str) -> Result<(), String> {
    if !snapshot_names(dir, session)?.iter().any(|saved|saved == name) { return Err("快照不存在".into()); }
    let bytes = fs::read(snapshot_dir(dir, session).join(name)).map_err(|_| "无法读取快照")?;
    let plain = Zeroizing::new(decrypt(session.key.as_ref().ok_or("请先登录")?, &aad(&session.account_id), &bytes)?);
    let data: Value = serde_json::from_slice(&plain).map_err(|_| "快照格式损坏")?;
    validate_data(&data)?; create_snapshot(dir, session)?; store(dir, session, &data)
}
fn title(entry: &Value) -> &str {
    let title = entry["title"].as_str().unwrap_or_default().trim();
    if !title.is_empty() { return title; }
    match entry["kind"].as_str() {
        Some("book") => "未命名小说",
        Some("chapter") => "未命名章节",
        _ => "未命名文稿",
    }
}
fn body(entry: &Value) -> &str { entry["body"].as_str().unwrap_or("") }
fn select_documents<'a>(data: &'a Value, scope: &str, target: &str) -> Result<Vec<&'a Value>, String> {
    let docs = data["documents"].as_array().ok_or("文库格式无效")?;
    let selected: Vec<_> = match scope {
        "document" | "book" => {
            let entry = docs.iter().find(|d| d["id"] == target).ok_or("文稿不存在")?;
            if entry["kind"] == "book" { docs.iter().filter(|d| d["kind"] == "chapter" && d["bookId"] == target).collect() }
            else if scope == "book" { return Err("小说作品不存在".into()); }
            else { vec![entry] }
        },
        "folder" => {
            let books: Vec<_> = docs.iter().filter(|d| d["kind"] == "book" && d["folderId"] == target).map(|d| d["id"].clone()).collect();
            docs.iter().filter(|d| d["kind"] != "book" && (d["folderId"] == target || books.contains(&d["bookId"]))).collect()
        },
        "all" => docs.iter().filter(|d| d["kind"] != "book").collect(),
        _ => return Err("导出范围无效".into()),
    };
    if selected.is_empty() { return Err("此范围没有可导出的正文".into()); } Ok(selected)
}
fn export_text(entries: &[&Value], format: &str, book_title: Option<&str>) -> Result<String, String> {
    let heading = if book_title.is_some() { "##" } else { "#" };
    let chapters = entries.iter().map(|d| format!("{heading} {}\n\n{}", title(d), body(d))).collect::<Vec<_>>().join("\n\n---\n\n");
    let markdown = match book_title { Some(name) => format!("# {name}\n\n{chapters}"), None => chapters };
    match format {
        "md" => Ok(markdown),
        "txt" => {
            let text = entries.iter().map(|d| format!("{}\n\n{}", title(d), body(d))).collect::<Vec<_>>().join("\n\n");
            Ok(match book_title { Some(name) => format!("{name}\n\n{text}"), None => text })
        },
        "html" => {
            use pulldown_cmark::{Event, Tag, TagEnd};
            // Standalone export never loads remote images, raw HTML or external links.
            let events = pulldown_cmark::Parser::new_ext(&markdown, pulldown_cmark::Options::all()).filter_map(|event| match event {
                Event::Html(text) | Event::InlineHtml(text) => Some(Event::Text(text)),
                Event::Start(Tag::Image { .. } | Tag::Link { .. }) | Event::End(TagEnd::Image | TagEnd::Link) => None,
                other => Some(other),
            });
            let mut html = String::new(); pulldown_cmark::html::push_html(&mut html, events);
            Ok(format!("<!doctype html><html lang=\"zh-CN\"><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\"><title>零感卷轴导出</title><style>body{{max-width:760px;margin:48px auto;padding:0 24px;font:18px/1.9 serif}}pre{{white-space:pre-wrap}}table{{border-collapse:collapse}}td,th{{border:1px solid #bbb;padding:6px}}</style><body>{html}</body></html>"))
        },
        _ => Err("导出格式无效".into()),
    }
}
fn prepare_export(data: &Value, scope: &str, target: &str, format: &str) -> Result<(String, Vec<u8>), String> {
    let entries = select_documents(data, scope, target)?;
    let book_title = if matches!(scope, "document" | "book") {
        data["documents"].as_array().into_iter().flatten()
            .find(|entry| entry["kind"] == "book" && entry["id"] == target).map(title)
    } else { None };
    let export_title = book_title.unwrap_or_else(|| match scope {
        "document" => title(entries[0]),
        "folder" => data["folders"].as_array().into_iter().flatten()
            .find(|folder| folder["id"] == target).map(title).unwrap_or("分组文稿"),
        _ => "零感卷轴导出",
    });
    let content = if format == "html" || (book_title.is_none() && matches!(format, "md" | "txt")) {
        export_text(&entries, format, book_title)?.into_bytes()
    } else {
        let chapters: Vec<_> = entries.iter().map(|entry| book_export::Chapter {
            title: title(entry),
            body: body(entry),
        }).collect();
        book_export::render(format, export_title, &chapters, book_title.is_some())?
    };
    Ok((book_export::filename(export_title, format), content))
}
#[tauri::command]
pub async fn export_documents(app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String, scope: String, target: String, format: String) -> Result<bool, String> {
    let mime = book_export::mime(&format)?;
    let data = {
        let active = state.0.lock().map_err(|_| "账户状态不可用")?;
        let session = active.as_ref().ok_or("请先登录")?; verify_session(session, &account_id, &session_token)?;
        load(&data_dir(&app)?, session)?
    };
    let (filename, content) = tauri::async_runtime::spawn_blocking(move || prepare_export(&data, &scope, &target, &format))
        .await.map_err(|_| "导出任务失败")??;
    files::save(&app, &filename, mime, &content).await
}
fn collect_files(path: &Path, files: &mut Vec<PathBuf>, depth: usize) -> Result<(), String> {
    if depth > 20 { return Err("目录层级超过 20 层".into()); }
    let meta = fs::symlink_metadata(path).map_err(|_| "无法读取导入文件")?;
    if meta.file_type().is_symlink() { return Ok(()); }
    if meta.is_dir() {
        let mut children: Vec<_> = fs::read_dir(path).map_err(|_| "无法读取目录")?.filter_map(Result::ok).map(|e| e.path()).collect(); children.sort();
        for child in children { collect_files(&child, files, depth+1)?; }
    } else if meta.is_file() && path.extension().and_then(|s| s.to_str()).is_some_and(|s| ["md","txt","html","htm"].iter().any(|ext|s.eq_ignore_ascii_case(ext))) {
        if files.len() >= 5000 { return Err("导入文件数量超过 5000 个".into()); }
        files.push(path.to_path_buf());
    }
    Ok(())
}
fn import_files(data: &mut Value, files: &[PathBuf], book_id: &str, folder_id: &str) -> Result<usize, String> {
    let docs = data["documents"].as_array_mut().ok_or("文库格式无效")?;
    if !book_id.is_empty() && !docs.iter().any(|d| d["id"] == book_id && d["kind"] == "book") { return Err("小说作品不存在".into()); }
    let mut total = 0;
    for file in files {
        let size = fs::metadata(file).map_err(|_| "文件不可用")?.len(); total += size;
        if size > 8*1024*1024 || total > MAX_VAULT_BYTES as u64 { return Err("导入文件超过大小限制（单篇 8 MiB，总计 64 MiB）".into()); }
        let raw = fs::read_to_string(file).map_err(|_| "导入文件必须为 UTF-8 文本")?;
        let raw = if file.extension().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("html") || s.eq_ignore_ascii_case("htm")) {
            htmd::convert(&raw).map_err(|_| "无法转换导入的 HTML 文件")?
        } else { raw };
        docs.push(json!({"id":uuid(),"kind":if book_id.is_empty(){"note"}else{"chapter"},"title":file.file_stem().and_then(|s|s.to_str()).unwrap_or("导入文稿"),"body":raw.trim_start_matches('\u{feff}'),"bookId":if book_id.is_empty(){Value::Null}else{json!(book_id)},"folderId":if folder_id.is_empty(){Value::Null}else{json!(folder_id)},"updated":now()*1000}));
    }
    Ok(files.len())
}
#[tauri::command]
pub async fn import_documents(app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String, directory: bool, book_id: String, folder_id: String) -> Result<usize, String> {
    let Some(picked) = files::open(&app, directory, true, &["md","txt","html","htm"]).await? else { return Ok(0); };
    let mut files = vec![]; for path in &picked.paths { collect_files(path, &mut files, 0)?; }
    files.sort(); files.dedup();
    if files.is_empty() { return Err("未找到 .md、.txt 或 .html 文件".into()); }
    let active = state.0.lock().map_err(|_| "账户状态不可用")?;
    let session = active.as_ref().ok_or("请先登录")?; verify_session(session, &account_id, &session_token)?;
    let dir = data_dir(&app)?; let mut data = load(&dir, session)?;
    let count = import_files(&mut data, &files, &book_id, &folder_id)?;
    create_snapshot(&dir, session)?; store(&dir, session, &data)?; Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn library() -> Value { json!({"version":1,"folders":[],"documents":[{"id":"book","kind":"book","title":"作品","body":"","folderId":"group"},{"id":"ch","kind":"chapter","title":"第一章","body":"**中文** English <script>alert(1)</script>","bookId":"book","folderId":null}]}) }
    #[test] fn export_book_and_group_include_chapters_and_escape_html() {
        let data=library(); let entries=select_documents(&data,"document","book").unwrap();
        assert_eq!(entries.len(),1); assert_eq!(select_documents(&data,"folder","group").unwrap().len(),1);
        let md = export_text(&entries, "md", Some("改名后的小说")).unwrap();
        assert!(md.starts_with("# 改名后的小说\n\n## 第一章\n\n**中文**"));
        assert!(export_text(&entries, "txt", Some("改名后的小说")).unwrap().starts_with("改名后的小说\n\n第一章"));
        let html = export_text(&entries, "html", Some("改名后的小说")).unwrap();
        assert!(html.contains("<h1>改名后的小说</h1>"));
        assert!(html.contains("<h2>第一章</h2>"));
        assert!(html.contains("<strong>中文</strong>"));
        assert!(!html.contains("<script>"));
    }
    #[test]
    fn book_exports_keep_chapter_order_and_reader_navigation() {
        use std::io::{Cursor, Read};

        let mut data = library();
        data["documents"][0]["title"] = json!("灯塔 & 海");
        data["documents"][1]["title"] = json!("序章 [潮声]");
        data["documents"][1]["body"] = json!("风吹过海面。**中文**\n\n段落标题\n---\n\n# 夜晚\n\n- [x] 点灯\n\n脚注[^a]。\n\n[^a]: 一行脚注\n\n~~~text\n# 代码里的井号");
        let docs = data["documents"].as_array_mut().unwrap();
        docs.push(json!({"kind":"note", "id":"note", "title":"独立文稿", "body":"不属于小说"}));
        docs.push(json!({"kind":"chapter", "id":"next", "title":"第二章归港", "bookId":"book",
            "body": "船从雾里出现，沿着灯塔的指引回到岸边。\n\n".repeat(120) + "<!-- 草稿标记"}));
        docs.push(json!({"kind":"chapter", "id":"end", "title":"尾声", "bookId":"book", "body":""}));

        let (filename, txt) = prepare_export(&data, "book", "book", "txt").unwrap();
        assert_eq!(filename, "灯塔 & 海.txt");
        assert!(book_export::filename(&"小说".repeat(100), "epub").len() < 255);
        assert_eq!(book_export::filename("CON.小说", "docx"), "_CON.小说.docx");
        let txt = String::from_utf8(txt).unwrap();
        assert!(txt.starts_with("灯塔 & 海\n\n第1章 序章 [潮声]\n\n风吹过海面。中文"));
        assert!(txt.contains("\n第二章 归港\n"));
        assert!(txt.ends_with("\n第3章 尾声\n"));
        assert!(!txt.contains("独立文稿"));

        let (_, markdown) = prepare_export(&data, "document", "book", "md").unwrap();
        let markdown = String::from_utf8(markdown).unwrap();
        assert!(markdown.contains("### 夜晚\n") && markdown.contains("#### 段落标题\n"));
        assert!(markdown.contains("~~~text\n# 代码里的井号\n~~~\n"));
        assert!(markdown.contains("~~~html\n<!-- 草稿标记\n~~~\n"));
        use pulldown_cmark::{Event, HeadingLevel, Parser, Tag};
        let chapter_count = Parser::new(&markdown).filter(|event| matches!(event,
            Event::Start(Tag::Heading { level: HeadingLevel::H2, .. })
        )).count();
        assert_eq!(chapter_count, 3);

        let (_, epub) = prepare_export(&data, "book", "book", "epub").unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(epub)).unwrap();
        {
            let mimetype = archive.by_index(0).unwrap();
            assert_eq!(mimetype.name(), "mimetype");
            assert_eq!(mimetype.compression(), zip::CompressionMethod::Stored);
        }
        let mut part = String::new();
        archive.by_name("EPUB/nav.xhtml").unwrap().read_to_string(&mut part).unwrap();
        assert!(part.find("chapter-1.xhtml#chapter-1").unwrap() < part.find("chapter-2.xhtml#chapter-2").unwrap());
        assert!(part.contains("chapter-3.xhtml#chapter-3"));
        part.clear();
        archive.by_name("EPUB/chapter-1.xhtml").unwrap().read_to_string(&mut part).unwrap();
        assert!(part.contains("<strong>中文</strong>"));
        assert!(part.contains("href=\"#note-1\""));

        let (_, docx) = prepare_export(&data, "book", "book", "docx").unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
        part.clear();
        archive.by_name("word/document.xml").unwrap().read_to_string(&mut part).unwrap();
        assert_eq!(part.matches(r#"w:val="Heading1""#).count(), 3);
        assert_eq!(part.matches("<w:pageBreakBefore/>").count(), 2);
        part.clear();
        archive.by_name("word/styles.xml").unwrap().read_to_string(&mut part).unwrap();
        assert!(part.contains(r#"<w:outlineLvl w:val="0"/>"#));

        let (_, pdf) = prepare_export(&data, "book", "book", "pdf").unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.windows(b"/Outlines".len()).any(|bytes| bytes == b"/Outlines"));
    }
    #[test] fn batch_import_preserves_utf8_and_assigns_book() {
        let temp=tempfile::tempdir().unwrap(); let file=temp.path().join("第二章.md");fs::write(&file,"中文\n**bold**").unwrap();
        let mut data=library(); assert_eq!(import_files(&mut data,&[file],"book","").unwrap(),1);
        assert_eq!(data["documents"][2]["body"],"中文\n**bold**"); assert_eq!(data["documents"][2]["bookId"],"book");validate_data(&data).unwrap();
    }
    #[test] fn snapshots_are_encrypted_and_pruned_to_twenty() {
        let temp=tempfile::tempdir().unwrap(); let dir=temp.path().to_path_buf();
        let session=Session{username:"test".into(),account_id:uuid(),token:uuid(),last_snapshot:0,key:Some(Zeroizing::new(random_bytes::<32>()))};
        let data=library();store(&dir,&session,&data).unwrap();for _ in 0..23 {create_snapshot(&dir,&session).unwrap();}
        let names=snapshot_names(&dir,&session).unwrap();assert_eq!(names.len(),20);
        let sealed=fs::read(snapshot_dir(&dir,&session).join(&names[0])).unwrap();assert!(!String::from_utf8_lossy(&sealed).contains("中文"));
        let plain=decrypt(session.key.as_ref().unwrap(),&aad(&session.account_id),&sealed).unwrap(); assert_eq!(serde_json::from_slice::<Value>(&plain).unwrap(),data);
    }
    #[test] fn restore_keeps_current_copy_and_rejects_tampered_snapshots() {
        let temp=tempfile::tempdir().unwrap();let dir=temp.path().to_path_buf();
        let session=Session{username:"test".into(),account_id:uuid(),token:uuid(),last_snapshot:0,key:Some(Zeroizing::new(random_bytes::<32>()))};
        let old=library();store(&dir,&session,&old).unwrap();let saved=create_snapshot(&dir,&session).unwrap();
        let mut next=old.clone();next["documents"][1]["body"]=json!("新稿");store(&dir,&session,&next).unwrap();
        restore_snapshot(&dir,&session,&saved).unwrap();assert_eq!(load(&dir,&session).unwrap(),old);assert_eq!(snapshot_names(&dir,&session).unwrap().len(),2);
        assert!(restore_snapshot(&dir,&session,"../accounts.json").is_err());
        fs::write(snapshot_dir(&dir,&session).join(&saved),b"damaged").unwrap();assert!(restore_snapshot(&dir,&session,&saved).is_err());assert_eq!(load(&dir,&session).unwrap(),old);
    }
}
