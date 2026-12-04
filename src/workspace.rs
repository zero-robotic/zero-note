//! Filesystem workspace; Markdown and images remain ordinary, portable files.
use crate::editor::MarkdownEditor;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zui::widgets::{TreeItem, TreeItemId};

type Result<T> = std::result::Result<T, String>;
const MAX_DOCUMENT_BYTES: u64 = 8 * 1024 * 1024;

pub struct Workspace {
    pub root: PathBuf,
    pub tree: Vec<TreeItem>,
    pub files: BTreeMap<u64, PathBuf>,
}
impl Workspace {
    pub fn open(path: &Path) -> Result<(Self, Option<u64>)> {
        let path =
            fs::canonicalize(path).map_err(|e| format!("无法打开 {}：{e}", path.display()))?;
        let target = path.is_file().then(|| path.clone());
        if target.is_some() && !is_markdown(&path) {
            return Err("请选择 Markdown 文件或文件夹".into());
        }
        let root = if target.is_some() {
            path.parent().ok_or("文件没有父目录")?.to_owned()
        } else {
            path
        };
        let mut workspace = Self {
            root: root.clone(),
            tree: Vec::new(),
            files: BTreeMap::new(),
        };
        let mut next = 1;
        let mut item = TreeItem::new(
            TreeItemId(0),
            root.file_name()
                .unwrap_or(root.as_os_str())
                .to_string_lossy(),
        );
        item.children = workspace.scan(&root, &mut next, 0)?;
        let selected = target.and_then(|path| {
            workspace
                .files
                .iter()
                .find(|(_, p)| **p == path)
                .map(|(id, _)| *id)
        });
        workspace.tree.push(item);
        Ok((workspace, selected))
    }
    fn scan(&mut self, directory: &Path, next: &mut u64, depth: usize) -> Result<Vec<TreeItem>> {
        if depth > 48 {
            return Err("目录嵌套过深（最多 48 层）".into());
        }
        let mut entries = Vec::new();
        for entry in fs::read_dir(directory)
            .map_err(|e| format!("无法读取目录 {}：{e}", directory.display()))?
        {
            let entry = entry.map_err(|e| e.to_string())?;
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.')
                || kind.is_symlink()
                || (kind.is_dir() && name.ends_with(".assets"))
            {
                continue;
            }
            if kind.is_dir() || (kind.is_file() && is_markdown(&entry.path())) {
                entries.push((!kind.is_dir(), name, entry.path()));
            }
        }
        entries.sort_by(|a, b| {
            (&a.0, a.1.to_lowercase(), &a.1).cmp(&(&b.0, b.1.to_lowercase(), &b.1))
        });
        let mut items = Vec::new();
        for (file, name, path) in entries {
            if *next > 10_000 {
                return Err("工作区超过 10000 个目录或文档，请打开更小的文件夹".into());
            }
            let id = *next;
            *next += 1;
            let mut item = TreeItem::new(TreeItemId(id), name);
            if file {
                self.files.insert(id, path);
            } else {
                item.children = self.scan(&path, next, depth + 1)?;
            }
            items.push(item);
        }
        Ok(items)
    }
}
fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown"))
}
fn read_document(path: &Path) -> Result<String> {
    let file = fs::File::open(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_DOCUMENT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_DOCUMENT_BYTES {
        return Err("文档超过 8 MB，暂不支持打开".into());
    }
    String::from_utf8(bytes).map_err(|_| "文档不是有效的 UTF-8 编码".into())
}

pub struct DocumentSession {
    pub path: PathBuf,
    pub editor: MarkdownEditor,
    saved: String,
}
impl DocumentSession {
    pub fn open(path: PathBuf) -> Result<Self> {
        let saved = read_document(&path)?;
        let editor = MarkdownEditor::new(&saved)
            .with_image_base(path.parent().ok_or("文件没有父目录")?.to_owned());
        Ok(Self {
            path,
            editor,
            saved,
        })
    }
    pub fn dirty(&self) -> bool {
        self.editor.source() != self.saved
    }
    pub fn save(&mut self) -> Result<()> {
        if !self.dirty() {
            return Ok(());
        }
        if read_document(&self.path)? != self.saved {
            return Err(format!(
                "{} 已被其他程序修改，未覆盖磁盘内容。请先备份当前编辑内容并处理冲突。",
                self.path.display()
            ));
        }
        let source = self.editor.source();
        let parent = self.path.parent().ok_or("文件没有父目录")?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        temporary
            .as_file()
            .set_permissions(
                fs::metadata(&self.path)
                    .map_err(|e| e.to_string())?
                    .permissions(),
            )
            .map_err(|e| e.to_string())?;
        temporary
            .write_all(source.as_bytes())
            .map_err(|e| e.to_string())?;
        temporary.as_file().sync_all().map_err(|e| e.to_string())?;
        // Recheck after preparing the replacement to narrow the conflict window.
        if read_document(&self.path)? != self.saved {
            return Err("保存过程中磁盘文件发生变化，已取消保存".into());
        }
        temporary
            .persist(&self.path)
            .map_err(|e| format!("保存失败：{e}"))?;
        self.saved = source;
        Ok(())
    }
    pub fn import_image(&mut self, source: &Path) -> Result<()> {
        let extension = source
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(
            extension.as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
        ) {
            return Err("请选择 PNG、JPEG、GIF、WebP 或 BMP 图片".into());
        }
        let file = fs::File::open(source).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        file.take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err("图片文件超过 16 MB".into());
        }
        crate::editor::validate_image(&bytes)?;
        let parent = self.path.parent().ok_or("文件没有父目录")?;
        let mut folder = self.path.file_stem().ok_or("文档名无效")?.to_os_string();
        folder.push(".assets");
        let directory = parent.join(&folder);
        if fs::symlink_metadata(&directory).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("图片目录不能是符号链接".into());
        }
        fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let mut image = tempfile::Builder::new()
            .prefix("image-")
            .suffix(&format!(".{extension}"))
            .tempfile_in(&directory)
            .map_err(|e| e.to_string())?;
        image.write_all(&bytes).map_err(|e| e.to_string())?;
        image.as_file().sync_all().map_err(|e| e.to_string())?;
        let (_, path) = image.keep().map_err(|e| e.to_string())?;
        let base = url::Url::from_directory_path(parent).map_err(|_| "无效的文档目录")?;
        let url = url::Url::from_file_path(path).map_err(|_| "无效的图片路径")?;
        let relative = base.make_relative(&url).ok_or("无法生成相对图片路径")?;
        self.editor.append(&format!("![图片]({relative})"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scan_real_hierarchy_and_read_documents_on_demand() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("工作/计划.assets")).unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join("工作/计划.md"), "# 计划\n\n内容\n").unwrap();
        fs::write(dir.path().join("工作/计划.assets/hidden.md"), "hidden").unwrap();
        fs::write(dir.path().join(".git/hidden.md"), "hidden").unwrap();
        fs::write(dir.path().join("welcome.MD"), "hello").unwrap();
        fs::write(dir.path().join("invalid.md"), [0xff]).unwrap();
        fs::write(dir.path().join("ignore.txt"), "text").unwrap();
        let (workspace, _) = Workspace::open(dir.path()).unwrap();
        let selected = workspace
            .files
            .iter()
            .find(|(_, path)| path.ends_with("工作/计划.md"))
            .map(|(id, _)| *id);
        assert_eq!(workspace.files.len(), 3);
        assert_eq!(workspace.tree[0].children[0].label, "工作");
        let id = selected.unwrap();
        let session = DocumentSession::open(workspace.files[&id].clone()).unwrap();
        assert_eq!(session.editor.source(), "# 计划\n\n内容\n");
        assert!(!session.dirty());
        assert!(DocumentSession::open(dir.path().join("invalid.md")).is_err());
    }
    #[test]
    fn save_roundtrip_and_conflicts_preserve_external_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("文档.md");
        fs::write(&path, "# 标题\r\n\r\n原文\r\n").unwrap();
        let mut document = DocumentSession::open(path.clone()).unwrap();
        document.editor.apply(1, "更新 **正文**".into());
        assert!(document.dirty());
        document.save().unwrap();
        assert!(!document.dirty());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# 标题\r\n\r\n更新 **正文**\r\n"
        );
        document.editor.apply(1, "第二次更新".into());
        fs::write(&path, "来自其他程序").unwrap();
        assert!(document.save().unwrap_err().contains("其他程序"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "来自其他程序");
        assert!(document.dirty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
    #[test]
    fn image_import_uses_document_assets_and_portable_relative_paths() {
        let dir = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        let path = dir.path().join("项目 计划.md");
        fs::write(&path, "正文").unwrap();
        let image = external.path().join("photo.png");
        image::RgbaImage::from_pixel(8, 4, image::Rgba([50, 100, 200, 255]))
            .save(&image)
            .unwrap();
        let mut document = DocumentSession::open(path.clone()).unwrap();
        document.import_image(&image).unwrap();
        document.import_image(&image).unwrap();
        let assets = dir.path().join("项目 计划.assets");
        assert_eq!(fs::read_dir(&assets).unwrap().count(), 2);
        assert!(document.dirty());
        assert!(document.editor.source().contains(".assets/"));
        assert!(
            !document
                .editor
                .source()
                .contains(external.path().to_str().unwrap())
        );
        document.save().unwrap();
        let source = fs::read_to_string(&path).unwrap();
        let base = url::Url::from_directory_path(dir.path()).unwrap();
        let mut count = 0;
        for event in pulldown_cmark::Parser::new(&source) {
            if let pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image { dest_url, .. }) = event
            {
                let path = base.join(&dest_url).unwrap().to_file_path().unwrap();
                assert!(path.is_file());
                assert_eq!(path.parent().unwrap(), assets);
                count += 1;
            }
        }
        assert_eq!(count, 2);
        let (workspace, _) = Workspace::open(dir.path()).unwrap();
        assert_eq!(
            workspace.tree[0].children.len(),
            1,
            "asset directory is not a notebook folder"
        );
    }
    #[cfg(unix)]
    #[test]
    fn scanner_skips_symlink_cycles() {
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(dir.path(), dir.path().join("cycle")).unwrap();
        assert!(Workspace::open(dir.path()).unwrap().0.files.is_empty());
    }
}
