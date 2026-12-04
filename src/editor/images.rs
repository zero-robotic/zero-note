//! Background loading shared by a document's blocks. UI code only polls handles.
use std::{
    cell::RefCell,
    collections::HashMap,
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::Duration,
};
use zui::paint::{ImageLimits, ImageResource};
use zui::types::Extent;

const MAX_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum ImageState {
    Loading,
    Ready(ImageResource),
    Failed(String),
}
type Handle = Arc<Mutex<ImageState>>;
type Job = (PathBuf, String, Handle);

#[derive(Clone)]
pub struct ImageCache {
    base: PathBuf,
    entries: Rc<RefCell<HashMap<String, Handle>>>,
}
impl Default for ImageCache {
    fn default() -> Self {
        Self::new(std::env::current_dir().unwrap_or_default())
    }
}
impl ImageCache {
    pub fn new(base: PathBuf) -> Self {
        Self {
            base,
            entries: Default::default(),
        }
    }
    pub fn get(&self, destination: &str) -> ImageState {
        let mut entries = self.entries.borrow_mut();
        let handle = entries.entry(destination.to_owned()).or_insert_with(|| {
            let handle = Arc::new(Mutex::new(ImageState::Loading));
            if worker()
                .send((self.base.clone(), destination.to_owned(), handle.clone()))
                .is_err()
            {
                *handle.lock().unwrap() = ImageState::Failed("图片加载服务不可用".into());
            }
            handle
        });
        handle.lock().unwrap().clone()
    }
}

fn worker() -> &'static mpsc::Sender<Job> {
    static WORKER: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<Job>();
        // A fixed number of workers keeps large documents from spawning a thread per image.
        let receiver = Arc::new(Mutex::new(receiver));
        for _ in 0..2 {
            let receiver = receiver.clone();
            std::thread::spawn(move || {
                loop {
                    let job = receiver.lock().unwrap().recv();
                    let Ok((base, destination, handle)) = job else {
                        break;
                    };
                    let state = match load(&base, &destination) {
                        Ok(image) => ImageState::Ready(image),
                        Err(error) => ImageState::Failed(error),
                    };
                    *handle.lock().unwrap() = state;
                }
            });
        }
        sender
    })
}

fn read_limited(reader: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "读取图片失败")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("图片文件超过 16 MB".into());
    }
    Ok(bytes)
}

fn load(base: &Path, destination: &str) -> Result<ImageResource, String> {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let agent = AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .max_redirects(5)
            .build()
            .into()
    });
    load_with_agent(base, destination, agent)
}

fn load_with_agent(
    base: &Path,
    destination: &str,
    agent: &ureq::Agent,
) -> Result<ImageResource, String> {
    let bytes = match url::Url::parse(destination) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => {
            let mut response = agent
                .get(url.as_str())
                .call()
                .map_err(|_| "网络图片加载失败")?;
            read_limited(response.body_mut().as_reader())?
        }
        Ok(url) if url.scheme() == "file" => {
            let path = url.to_file_path().map_err(|_| "无效的本地图片路径")?;
            read_limited(File::open(path).map_err(|_| "找不到或无法读取图片")?)?
        }
        Ok(_) => return Err("不支持的图片地址".into()),
        Err(_) => {
            // Resolve Markdown's percent-encoded relative paths (including spaces).
            let root = url::Url::from_directory_path(base).map_err(|_| "无效的图片目录")?;
            let path = root
                .join(destination)
                .ok()
                .and_then(|u| u.to_file_path().ok())
                .ok_or("无效的本地图片路径")?;
            read_limited(File::open(path).map_err(|_| "找不到或无法读取图片")?)?
        }
    };
    decode(&bytes)
}

pub(super) fn decode(bytes: &[u8]) -> Result<ImageResource, String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "无法识别图片格式")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(MAX_BYTES);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|_| "图片格式不支持、已损坏或尺寸过大")?;
    let extent = Extent::new(decoded.width(), decoded.height());
    if u64::from(extent.width) * u64::from(extent.height) * 4 > MAX_BYTES {
        return Err("图片尺寸过大".into());
    }
    ImageResource::from_rgba8(
        extent,
        decoded.into_rgba8().into_raw(),
        ImageLimits::default(),
    )
    .map_err(|_| "图片尺寸过大".into())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub struct Fixture {
        pub dir: PathBuf,
    }
    impl Fixture {
        pub fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "zero-note-images-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let pixels = image::RgbaImage::from_fn(900, 300, |x, y| {
                if x < 450 {
                    image::Rgba([220, 70, 40, 255])
                } else if y < 150 {
                    image::Rgba([50, 160, 220, 255])
                } else {
                    image::Rgba([80, 200, 100, 255])
                }
            });
            pixels.save(dir.join("sample image.png")).unwrap();
            Self { dir }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn local_paths_decode_and_fail_without_panicking() {
        let fixture = Fixture::new();
        for destination in [
            "sample%20image.png".to_string(),
            fixture
                .dir
                .join("sample image.png")
                .to_string_lossy()
                .into_owned(),
            url::Url::from_file_path(fixture.dir.join("sample image.png"))
                .unwrap()
                .to_string(),
        ] {
            let image = load(&fixture.dir, &destination).unwrap();
            assert_eq!(image.extent(), Extent::new(900, 300));
            assert_eq!(&image.bytes()[..4], &[220, 70, 40, 255]);
        }
        assert!(load(&fixture.dir, "missing.png").is_err());
        assert!(load(&fixture.dir, "ftp://example.com/image.png").is_err());
        assert!(decode(b"not an image").is_err());
        assert!(read_limited(std::io::repeat(0).take(MAX_BYTES + 1)).is_err());
        let large = image::RgbaImage::new(4097, 1);
        let mut bytes = Cursor::new(Vec::new());
        large.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        assert!(decode(bytes.get_ref()).is_err());
    }

    #[test]
    fn background_loading_reuses_decoded_resource() {
        let fixture = Fixture::new();
        let cache = ImageCache::new(fixture.dir.clone());
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let image = loop {
            match cache.get("sample%20image.png") {
                ImageState::Ready(image) => break image,
                ImageState::Failed(error) => panic!("{error}"),
                ImageState::Loading => {
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        };
        assert_eq!(cache.get("sample%20image.png"), ImageState::Ready(image));
    }
    #[test]
    fn http_images_follow_redirects_and_report_missing_resources() {
        use std::io::Write;
        use std::net::TcpListener;
        let fixture = Fixture::new();
        let bytes = std::fs::read(fixture.dir.join("sample image.png")).unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let thread = std::thread::spawn(move || {
            for response in [
                b"HTTP/1.1 302 Found\r\nLocation: /image.png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                [format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).into_bytes(), bytes].concat(),
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
            ] {
                let (mut socket, _) = server.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    socket.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                socket.write_all(&response).unwrap();
            }
        });
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .into();
        let result =
            load_with_agent(&fixture.dir, &format!("http://{address}/redirect"), &agent).unwrap();
        assert_eq!(result.extent(), Extent::new(900, 300));
        assert!(
            load_with_agent(&fixture.dir, &format!("http://{address}/missing"), &agent).is_err()
        );
        thread.join().unwrap();
    }
}
