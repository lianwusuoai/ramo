//! 读取浏览器导出的 Netscape 书签 HTML。只保留文件夹、标题和网页链接。
//! 不打开网址，不执行脚本，不读取书签图标。
use crate::html_token::{Token, Tokens, attribute, decode};
use crate::{Builder, ImportError, MAX_DEPTH, Outline, is_web_link};

pub fn parse(bytes: &[u8], title: &str) -> Result<Outline, ImportError> {
    let html = crate::decode(bytes)?;
    let mut b = Builder::new();
    let root = b.push(0, title.to_owned())?;
    let mut folders = vec![root];
    let mut pending = None;
    let mut reading = None;
    let mut text = String::new();
    let mut href = None;
    let mut seen = false;
    for token in Tokens::new(html) {
        let parent = folders.last().copied().unwrap_or(root);
        match token {
            Token::Open(tag, _) if tag == "dl" => {
                if folders.len() >= MAX_DEPTH {
                    return Err(ImportError::TooDeep { limit: MAX_DEPTH });
                }
                folders.push(pending.take().unwrap_or(parent));
                seen = true;
            }
            Token::Close(tag) if tag == "dl" => {
                if folders.len() > 1 {
                    folders.pop();
                }
                pending = None;
            }
            Token::Open(tag, attrs) if tag == "h3" || tag == "a" => {
                text.clear();
                href = if tag == "a" {
                    attribute(attrs, "href")
                } else {
                    None
                };
                reading = Some(tag);
                pending = None;
            }
            Token::Text(t) if reading.is_some() => text.push_str(&decode(t)),
            Token::Close(tag) if reading.as_ref() == Some(&tag) => {
                reading = None;
                let label = text.trim();
                if tag == "h3" {
                    pending = Some(b.push(parent, label.to_owned())?);
                } else if let Some(url) = href.take()
                    && is_web_link(&url)
                    && !url.chars().any(char::is_control)
                {
                    let link = url.trim();
                    let index = b.push(
                        parent,
                        if label.is_empty() { link } else { label }.to_owned(),
                    )?;
                    if let Some(node) = b.node_mut(index) {
                        node.link = Some(link.to_owned());
                    }
                } else {
                    b.skip("href");
                }
            }
            _ => {}
        }
    }
    if !seen || b.last() == Some(root) {
        return Err(ImportError::Malformed(
            "没找到书签，请选择浏览器导出的 HTML 书签文件".into(),
        ));
    }
    Ok(b.finish(Some(title.to_owned()), title))
}
