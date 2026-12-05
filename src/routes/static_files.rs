//! 发布编辑器运行所需的静态资源。

use std::path::{Path, PathBuf};

use actix_files::NamedFile;
use actix_web::{
    HttpRequest, HttpResponse,
    http::{Method, header},
    web,
};
use percent_encoding::percent_decode_str;

use crate::error::AppError;

/// 静态资源所在的前端目录。
#[derive(Clone, Debug)]
pub struct StaticFiles {
    root: PathBuf,
}

impl StaticFiles {
    /// 使用指定目录提供前端资源。
    #[must_use]
    pub const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// 返回实际使用的前端资源目录。
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl Default for StaticFiles {
    fn default() -> Self {
        let executable = std::env::current_exe().ok();
        let current_dir = std::env::current_dir().ok();
        Self::new(default_root(
            executable.as_deref(),
            current_dir.as_deref(),
            Path::new(env!("CARGO_MANIFEST_DIR")),
        ))
    }
}

fn default_root(
    executable: Option<&Path>,
    current_dir: Option<&Path>,
    manifest_dir: &Path,
) -> PathBuf {
    let executable_root = executable
        .and_then(Path::parent)
        .map(|dir| dir.join("frontend"));
    let current_root = current_dir.map(|dir| dir.join("frontend"));
    executable_root
        .into_iter()
        .chain(current_root)
        .find(|path| path.join("index.html").is_file())
        .unwrap_or_else(|| manifest_dir.join("frontend"))
}

// 公开清单与编辑器加载的资源保持一致。测试、包清单和其他源码不公开。
const PUBLIC_FILES: &[&str] = &[
    "/index.html",
    "/css/style.css",
    "/js/api.js",
    "/js/app.js",
    "/js/drafts.js",
    "/js/document-check.js",
    "/js/document-runtime.js",
    "/js/document-worker.js",
    "/js/editor.js",
    "/js/history.js",
    "/js/sync.js",
    "/vendor/dompurify/purify.min.js",
    "/vendor/document-wasm/document_wasm.js",
    "/vendor/document-wasm/document_wasm_bg.wasm",
    "/vendor/marked/marked.min.js",
    "/vendor/katex/katex.min.js",
    "/vendor/katex/katex.min.css",
    "/vendor/marked-katex-extension/index.umd.js",
];

/// 未命中 API 路由时，检查已授权的静态资源路径。
///
/// # Errors
///
/// 路径不在资源清单中或文件不可用时，返回统一的 404 错误。
pub async fn fallback(
    request: HttpRequest,
    config: Option<web::Data<StaticFiles>>,
) -> Result<HttpResponse, AppError> {
    let decoded = percent_decode_str(request.uri().path())
        .decode_utf8()
        .map_err(|_| AppError::NotFound)?;
    let path = decoded.as_ref();
    if path != "/" && !PUBLIC_FILES.contains(&path) && !is_public_font(path) {
        return Err(AppError::NotFound);
    }
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return Ok(HttpResponse::MethodNotAllowed()
            .insert_header((header::ALLOW, "GET, HEAD"))
            .finish());
    }
    let relative_path = if path == "/" {
        "index.html"
    } else {
        path.trim_start_matches('/')
    };
    serve_file(&request, config, relative_path).await
}

fn is_public_font(path: &str) -> bool {
    let Some(filename) = path.strip_prefix("/vendor/katex/fonts/") else {
        return false;
    };
    let Some((stem, extension)) = filename.rsplit_once('.') else {
        return false;
    };
    let Some(name) = stem.strip_prefix("KaTeX_") else {
        return false;
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && matches!(extension, "woff" | "woff2" | "ttf")
}

async fn serve_file(
    request: &HttpRequest,
    config: Option<web::Data<StaticFiles>>,
    path: &str,
) -> Result<HttpResponse, AppError> {
    let root = config.map_or_else(|| StaticFiles::default().root, |value| value.root.clone());
    let relative = PathBuf::from(path);
    // 解析符号链接后再次核对根目录，避免从公开位置指向目录外的文件。
    let file_path = web::block(move || {
        let root = root.canonicalize()?;
        let file = root.join(relative).canonicalize()?;
        if file.starts_with(&root) && file.is_file() {
            Ok(file)
        } else {
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        }
    })
    .await
    .map_err(|_| AppError::NotFound)?
    .map_err(|_| AppError::NotFound)?;
    let file = NamedFile::open_async(file_path)
        .await
        .map_err(|_| AppError::NotFound)?
        .disable_content_disposition()
        .use_etag(false)
        .use_last_modified(false)
        .prefer_utf8(true);
    let mut response = file.into_response(request);
    let font_content_type = match Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
    {
        Some("woff2") => Some("font/woff2"),
        Some("woff") => Some("font/woff"),
        Some("ttf") => Some("font/ttf"),
        _ => None,
    };
    if let Some(content_type) = font_content_type {
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static(content_type),
        );
    }
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::default_root;

    #[test]
    fn default_root_prefers_executable_then_current_directory() {
        let test_root =
            std::env::temp_dir().join(format!("mce-static-root-{}", uuid::Uuid::new_v4()));
        let exe_dir = test_root.join("executable");
        let cwd = test_root.join("working");
        let manifest = test_root.join("build");
        let exe_frontend = exe_dir.join("frontend");
        let cwd_frontend = cwd.join("frontend");
        std::fs::create_dir_all(&exe_frontend).unwrap();
        std::fs::create_dir_all(&cwd_frontend).unwrap();
        std::fs::write(exe_frontend.join("index.html"), "executable").unwrap();
        std::fs::write(cwd_frontend.join("index.html"), "working").unwrap();
        let executable = exe_dir.join("editor.exe");

        assert_eq!(
            default_root(Some(&executable), Some(&cwd), &manifest),
            exe_frontend
        );
        std::fs::remove_file(exe_frontend.join("index.html")).unwrap();
        assert_eq!(
            default_root(Some(&executable), Some(&cwd), &manifest),
            cwd_frontend
        );
        std::fs::remove_file(cwd_frontend.join("index.html")).unwrap();
        assert_eq!(
            default_root(Some(&executable), Some(&cwd), &manifest),
            manifest.join("frontend")
        );
        assert_eq!(
            default_root(None, None, &manifest),
            manifest.join("frontend")
        );

        std::fs::remove_dir_all(test_root).unwrap();
    }
}
