//! Gerador de UI: versão enxuta da ideia do open-lovable (firecrawl/open-lovable, MIT).
//!
//! Em vez de sandbox na nuvem (E2B/Vercel), Firecrawl e chaves de provedores, o
//! gerador usa o próprio gateway local (`/v1/chat/completions`) com a chave do
//! proxy e devolve um único arquivo HTML autocontido, que o frontend mostra num
//! `<iframe sandbox>`. A referência por URL é baixada aqui mesmo, sem Firecrawl.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Limite de caracteres da página de referência enviada ao modelo.
const REFERENCE_MAX_CHARS: usize = 30_000;
/// Limite de bytes baixados da página de referência.
const REFERENCE_MAX_BYTES: usize = 2 * 1024 * 1024;
/// Limite do HTML atual enviado para refinamento.
const CURRENT_HTML_MAX_CHARS: usize = 120_000;
const GENERATION_TIMEOUT_SECS: u64 = 300;

const SYSTEM_PROMPT: &str = r#"You are a senior front-end engineer who builds polished web pages.
Return ONE complete, self-contained HTML document and nothing else.

Hard rules:
- Output exactly one ```html fenced block containing the full document, from <!DOCTYPE html> to </html>.
- Everything must be inline: CSS in <style>, JavaScript in <script>. Do NOT load anything from the network
  (no CDNs, no Tailwind CDN, no Google Fonts, no remote images). The preview blocks external requests.
- For images use inline SVG, CSS shapes or gradients; never <img src="http...">.
- Use semantic HTML, responsive layout (flex/grid, media queries) and accessible contrast.
- Use system font stacks. Keep JavaScript small and vanilla.
- Write visible text in the same language as the user's request.
- Do exactly what is asked. When editing an existing page, keep everything the user did not ask to change
  and still return the whole updated document."#;

#[derive(Debug, Clone, Deserialize)]
pub struct UiGenerateRequest {
    pub prompt: String,
    pub model: String,
    /// HTML da versão atual, quando o pedido é um refinamento.
    #[serde(default)]
    pub current_html: Option<String>,
    /// Página pública usada como referência visual/estrutural (clonagem).
    #[serde(default)]
    pub reference_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiGenerateResponse {
    pub html: String,
    pub model: String,
    /// Texto que o modelo escreveu fora do bloco de código (explicações).
    pub notes: Option<String>,
    pub reference_chars: Option<usize>,
}

/// Executa a geração usando o gateway local na porta informada.
pub async fn generate(
    port: u16,
    api_key: &str,
    req: UiGenerateRequest,
) -> Result<UiGenerateResponse, String> {
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return Err("Descreva a interface que você quer gerar.".to_string());
    }
    let model = req.model.trim();
    if model.is_empty() {
        return Err("Escolha um modelo.".to_string());
    }

    let reference = match req
        .reference_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        Some(url) => Some(fetch_reference(url).await?),
        None => None,
    };
    let reference_chars = reference.as_ref().map(|(_, text)| text.chars().count());

    let messages = build_messages(
        prompt,
        req.current_html.as_deref(),
        reference
            .as_ref()
            .map(|(url, text)| (url.as_str(), text.as_str())),
    );

    let client = rquest::Client::builder()
        .timeout(Duration::from_secs(GENERATION_TIMEOUT_SECS))
        .no_proxy()
        .build()
        .map_err(|e| format!("Falha ao criar o cliente HTTP: {}", e))?;

    let mut request = client
        .post(format!("http://127.0.0.1:{}/v1/chat/completions", port))
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({
            "model": model,
            "messages": messages,
            "stream": false,
            "temperature": 0.4,
        }));
    if !api_key.trim().is_empty() {
        request = request.bearer_auth(api_key.trim());
    }

    let resp = request
        .send()
        .await
        .map_err(|e| format!("Falha ao chamar o gateway local: {}", e))?;
    let status = resp.status();
    let body: serde_json::Value = resp.json().await.map_err(|e| {
        format!(
            "Resposta inválida do gateway (HTTP {}): {}",
            status.as_u16(),
            e
        )
    })?;
    if !status.is_success() {
        let detail = body
            .pointer("/error/message")
            .and_then(|v| v.as_str())
            .or_else(|| body.get("error").and_then(|v| v.as_str()))
            .unwrap_or("erro desconhecido");
        return Err(format!(
            "O gateway recusou a geração (HTTP {}): {}",
            status.as_u16(),
            detail
        ));
    }

    let content = message_text(&body).ok_or_else(|| "O modelo não devolveu texto.".to_string())?;
    let (html, notes) = extract_html(&content).ok_or_else(|| {
        "O modelo não devolveu um documento HTML. Tente de novo ou troque de modelo.".to_string()
    })?;

    Ok(UiGenerateResponse {
        html,
        model: model.to_string(),
        notes,
        reference_chars,
    })
}

fn build_messages(
    prompt: &str,
    current_html: Option<&str>,
    reference: Option<(&str, &str)>,
) -> Vec<serde_json::Value> {
    let mut user = String::new();
    if let Some((url, text)) = reference {
        user.push_str(&format!(
            "Reference page ({url}). Use it as the visual and structural reference: recreate its layout, sections, \
             hierarchy and copy faithfully, adapting as the request says. Simplified source:\n<reference>\n{text}\n</reference>\n\n"
        ));
    }
    match current_html.map(str::trim).filter(|h| !h.is_empty()) {
        Some(html) => {
            let html = truncate_chars(html, CURRENT_HTML_MAX_CHARS);
            user.push_str(&format!(
                "Current page:\n```html\n{html}\n```\n\nChange request: {prompt}\n\nReturn the full updated document."
            ));
        }
        None => user.push_str(&format!("Request: {prompt}")),
    }
    vec![
        serde_json::json!({ "role": "system", "content": SYSTEM_PROMPT }),
        serde_json::json!({ "role": "user", "content": user }),
    ]
}

/// Lê o texto da primeira escolha, aceitando `content` como string ou lista de partes.
fn message_text(body: &serde_json::Value) -> Option<String> {
    let content = body.pointer("/choices/0/message/content")?;
    if let Some(text) = content.as_str() {
        return Some(text.to_string());
    }
    let parts = content.as_array()?;
    let joined: String = parts
        .iter()
        .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
        .collect::<Vec<_>>()
        .join("");
    (!joined.is_empty()).then_some(joined)
}

/// Extrai o documento HTML da resposta: bloco ```html, outro bloco cercado com HTML,
/// ou o trecho entre `<!DOCTYPE`/`<html` e `</html>`. Devolve também as notas fora do código.
pub(crate) fn extract_html(content: &str) -> Option<(String, Option<String>)> {
    let lower = content.to_ascii_lowercase();

    // 1) Bloco cercado (```html ou ``` com HTML dentro).
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find("```") {
        let fence = search_from + rel;
        let after = fence + 3;
        let line_end = lower[after..].find('\n').map(|i| after + i)?;
        let lang = lower[after..line_end].trim();
        let body_start = line_end + 1;
        let close = lower[body_start..].find("```").map(|i| body_start + i);
        let body_end = close.unwrap_or(content.len());
        let body = content[body_start..body_end].trim();
        let body_lower = body.to_ascii_lowercase();
        let fenced_html = lang == "html"
            || body_lower.starts_with("<!doctype")
            || body_lower.starts_with("<html");
        if fenced_html && looks_like_document(&body_lower) {
            let mut notes = String::new();
            notes.push_str(content[..fence].trim());
            if let Some(c) = close {
                let tail = content[c + 3..].trim();
                if !tail.is_empty() {
                    if !notes.is_empty() {
                        notes.push('\n');
                    }
                    notes.push_str(tail);
                }
            }
            return Some((body.to_string(), (!notes.is_empty()).then_some(notes)));
        }
        match close {
            Some(c) => search_from = c + 3,
            None => break,
        }
    }

    // 2) Documento solto no texto.
    let start = lower.find("<!doctype").or_else(|| lower.find("<html"))?;
    let end = lower.rfind("</html>").map(|i| i + "</html>".len())?;
    if end <= start {
        return None;
    }
    let mut notes = String::new();
    notes.push_str(content[..start].trim());
    let tail = content[end..].trim();
    if !tail.is_empty() {
        if !notes.is_empty() {
            notes.push('\n');
        }
        notes.push_str(tail);
    }
    Some((
        content[start..end].trim().to_string(),
        (!notes.is_empty()).then_some(notes),
    ))
}

fn looks_like_document(lower: &str) -> bool {
    (lower.contains("<html") || lower.contains("<!doctype")) && lower.contains("</html>")
        || lower.contains("<body")
}

/// Valida a URL de referência: só http/https.
pub(crate) fn validate_reference_url(raw: &str) -> Result<url::Url, String> {
    let parsed = url::Url::parse(raw).map_err(|_| "URL de referência inválida.".to_string())?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        _ => Err("A URL de referência precisa começar com http:// ou https://.".to_string()),
    }
}

async fn fetch_reference(raw: &str) -> Result<(String, String), String> {
    let url = validate_reference_url(raw)?;
    let client = rquest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("Falha ao criar o cliente HTTP: {}", e))?;
    let resp = client
        .get(url.as_str())
        .header("Accept", "text/html,application/xhtml+xml")
        .header("User-Agent", "Mozilla/5.0 (UI generator)")
        .send()
        .await
        .map_err(|e| format!("Não foi possível abrir a URL de referência: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!(
            "A URL de referência respondeu HTTP {}.",
            resp.status().as_u16()
        ));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Falha ao ler a URL de referência: {}", e))?;
    let slice = &bytes[..bytes.len().min(REFERENCE_MAX_BYTES)];
    let html = String::from_utf8_lossy(slice);
    let simplified = simplify_reference_html(&html);
    if simplified.trim().is_empty() {
        return Err(
            "A página de referência veio vazia (talvez dependa de JavaScript).".to_string(),
        );
    }
    Ok((
        url.to_string(),
        truncate_chars(&simplified, REFERENCE_MAX_CHARS),
    ))
}

/// Reduz o HTML de referência ao que importa para o modelo: remove scripts, estilos
/// longos, SVGs, comentários e atributos ruidosos, e compacta espaços.
pub(crate) fn simplify_reference_html(html: &str) -> String {
    let mut out = html.to_string();
    for tag in ["script", "noscript", "svg", "iframe", "template"] {
        out = remove_elements(&out, tag);
    }
    out = remove_between(&out, "<!--", "-->");
    // Mantém só os primeiros estilos (dão pistas de cor/tipografia) e corta o resto.
    out = cap_elements(&out, "style", 2_000);
    out = strip_noisy_attributes(&out);
    let mut compact = String::with_capacity(out.len());
    let mut last_space = false;
    for ch in out.chars() {
        if ch.is_whitespace() {
            if !last_space {
                compact.push(if ch == '\n' { '\n' } else { ' ' });
            }
            last_space = true;
        } else {
            compact.push(ch);
            last_space = false;
        }
    }
    compact.trim().to_string()
}

fn remove_elements(html: &str, tag: &str) -> String {
    let open = format!("<{}", tag);
    let close = format!("</{}>", tag);
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while let Some(rel) = lower[i..].find(&open) {
        let start = i + rel;
        // Garante que é a tag (ex.: "<svg" e não "<svgfoo").
        let next = lower[start + open.len()..].chars().next();
        if !matches!(next, Some(c) if c == '>' || c == '/' || c.is_whitespace()) {
            out.push_str(&html[i..start + open.len()]);
            i = start + open.len();
            continue;
        }
        out.push_str(&html[i..start]);
        i = match lower[start..].find(&close) {
            Some(end) => start + end + close.len(),
            None => html.len(),
        };
    }
    out.push_str(&html[i..]);
    out
}

fn remove_between(html: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while let Some(rel) = html[i..].find(open) {
        let start = i + rel;
        out.push_str(&html[i..start]);
        i = match html[start..].find(close) {
            Some(end) => start + end + close.len(),
            None => html.len(),
        };
    }
    out.push_str(&html[i..]);
    out
}

fn cap_elements(html: &str, tag: &str, max_total: usize) -> String {
    let open = format!("<{}", tag);
    let close = format!("</{}>", tag);
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    let mut budget = max_total;
    while let Some(rel) = lower[i..].find(&open) {
        let start = i + rel;
        out.push_str(&html[i..start]);
        let end = match lower[start..].find(&close) {
            Some(e) => start + e + close.len(),
            None => html.len(),
        };
        let element = &html[start..end];
        if element.len() <= budget {
            out.push_str(element);
            budget -= element.len();
        }
        i = end;
    }
    out.push_str(&html[i..]);
    out
}

/// Remove atributos que só ocupam espaço (data-*, srcset, style muito longo, on*).
fn strip_noisy_attributes(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after = &rest[lt..];
        let Some(gt) = after.find('>') else {
            out.push_str(after);
            return out;
        };
        out.push_str(&clean_tag(&after[..=gt]));
        rest = &after[gt + 1..];
    }
    out.push_str(rest);
    out
}

fn clean_tag(tag: &str) -> String {
    if tag.starts_with("</") || tag.starts_with("<!") {
        return tag.to_string();
    }
    let inner = &tag[1..tag.len() - 1];
    let self_closing = inner.trim_end().ends_with('/');
    let inner = inner.trim_end().trim_end_matches('/');
    let mut parts = Vec::new();
    let name_end = inner
        .find(|c: char| c.is_whitespace())
        .unwrap_or(inner.len());
    parts.push(inner[..name_end].to_string());
    let attrs = &inner[name_end..];
    for (name, value) in parse_attributes(attrs) {
        let lname = name.to_ascii_lowercase();
        let noisy = lname.starts_with("data-")
            || lname.starts_with("on")
            || lname.starts_with("aria-")
            || matches!(
                lname.as_str(),
                "srcset"
                    | "sizes"
                    | "integrity"
                    | "crossorigin"
                    | "nonce"
                    | "jsaction"
                    | "jscontroller"
            )
            || (lname == "style" && value.as_deref().map(|v| v.len() > 200).unwrap_or(false))
            || (lname == "class" && value.as_deref().map(|v| v.len() > 300).unwrap_or(false));
        if noisy {
            continue;
        }
        match value {
            Some(v) => parts.push(format!("{}=\"{}\"", name, v)),
            None => parts.push(name),
        }
    }
    format!(
        "<{}{}>",
        parts.join(" "),
        if self_closing { " /" } else { "" }
    )
}

fn parse_attributes(s: &str) -> Vec<(String, Option<String>)> {
    let bytes: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_whitespace() && bytes[i] != '=' {
            i += 1;
        }
        if start == i {
            i += 1;
            continue;
        }
        let name: String = bytes[start..i].iter().collect();
        while i < bytes.len() && bytes[i].is_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == '=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_whitespace() {
                i += 1;
            }
            let value: String = if i < bytes.len() && (bytes[i] == '"' || bytes[i] == '\'') {
                let quote = bytes[i];
                i += 1;
                let vs = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                let v = bytes[vs..i].iter().collect();
                i += 1;
                v
            } else {
                let vs = i;
                while i < bytes.len() && !bytes[i].is_whitespace() {
                    i += 1;
                }
                bytes[vs..i].iter().collect()
            };
            out.push((name, Some(value.replace('"', "&quot;"))));
        } else {
            out.push((name, None));
        }
    }
    out
}

fn truncate_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((idx, _)) => format!("{}\n<!-- truncado -->", &s[..idx]),
        None => s.to_string(),
    }
}

/// Comando Tauri: gera ou refina uma página usando o gateway local em execução.
#[tauri::command]
pub async fn ui_generator_generate(
    state: tauri::State<'_, crate::commands::proxy::ProxyServiceState>,
    request: serde_json::Value,
) -> Result<UiGenerateResponse, String> {
    let req: UiGenerateRequest =
        serde_json::from_value(request).map_err(|e| format!("Pedido inválido: {}", e))?;
    let port = match state.primary_axum_server().await {
        Some(server) if *server.is_running.read().await => server.port,
        _ => {
            return Err(
                "O proxy não está em execução. Inicie-o na página Proxy da API.".to_string(),
            )
        }
    };
    let api_key = crate::modules::config::load_app_config()
        .map(|c| c.proxy.api_key)
        .unwrap_or_default();
    generate(port, &api_key, req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_fenced_html_and_notes() {
        let content =
            "Aqui está:\n```html\n<!DOCTYPE html>\n<html><body>Oi</body></html>\n```\nPronto.";
        let (html, notes) = extract_html(content).expect("html");
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.ends_with("</html>"));
        assert_eq!(notes.as_deref(), Some("Aqui está:\nPronto."));
    }

    #[test]
    fn extracts_unlabeled_fence_and_bare_document() {
        let fenced = "```\n<html><body>x</body></html>\n```";
        assert_eq!(
            extract_html(fenced).unwrap().0,
            "<html><body>x</body></html>"
        );

        let bare = "texto <!doctype html><html><body>y</body></html> fim";
        let (html, notes) = extract_html(bare).unwrap();
        assert_eq!(html, "<!doctype html><html><body>y</body></html>");
        assert_eq!(notes.as_deref(), Some("texto\nfim"));
    }

    #[test]
    fn skips_non_html_fences() {
        let content = "```css\nbody{}\n```\n```html\n<html><body>z</body></html>\n```";
        assert_eq!(
            extract_html(content).unwrap().0,
            "<html><body>z</body></html>"
        );
        assert!(extract_html("sem html aqui").is_none());
    }

    #[test]
    fn handles_multibyte_text_around_fences() {
        let content = "Ação ✅\n```html\n<html><body>çãé 🚀</body></html>\n```\nFim ✨";
        let (html, notes) = extract_html(content).unwrap();
        assert!(html.contains("🚀"));
        assert_eq!(notes.as_deref(), Some("Ação ✅\nFim ✨"));
    }

    #[test]
    fn reference_url_must_be_http() {
        assert!(validate_reference_url("https://example.com").is_ok());
        assert!(validate_reference_url("http://example.com/a").is_ok());
        assert!(validate_reference_url("file:///etc/passwd").is_err());
        assert!(validate_reference_url("javascript:alert(1)").is_err());
        assert!(validate_reference_url("nada").is_err());
    }

    #[test]
    fn simplifies_reference_html() {
        let html = r#"<html><head><script>var a=1;</script><style>h1{color:red}</style></head>
<body><!-- c --><h1 class="t" data-x="1" onclick="f()">Título</h1>
<svg viewBox="0 0 1 1"><path d="M0"/></svg><img src="a.png" srcset="a 1x, b 2x" alt="A">
<scripts>keep</scripts></body></html>"#;
        let out = simplify_reference_html(html);
        assert!(!out.contains("var a=1"));
        assert!(!out.contains("<!--"));
        assert!(!out.contains("<path"));
        assert!(!out.contains("data-x"));
        assert!(!out.contains("onclick"));
        assert!(!out.contains("srcset"));
        assert!(out.contains("h1{color:red}"));
        assert!(out.contains(r#"<h1 class="t">Título</h1>"#));
        assert!(out.contains(r#"alt="A""#));
        assert!(out.contains("<scripts>keep</scripts>"));
    }

    #[test]
    fn builds_edit_messages_with_current_html() {
        let msgs = build_messages(
            "mude a cor",
            Some("<html></html>"),
            Some(("https://e.com/", "<h1>x</h1>")),
        );
        assert_eq!(msgs.len(), 2);
        let user = msgs[1]["content"].as_str().unwrap();
        assert!(user.contains("https://e.com/"));
        assert!(user.contains("Current page"));
        assert!(user.contains("mude a cor"));
    }

    #[test]
    fn reads_string_and_part_content() {
        let a = serde_json::json!({"choices":[{"message":{"content":"oi"}}]});
        assert_eq!(message_text(&a).as_deref(), Some("oi"));
        let b = serde_json::json!({"choices":[{"message":{"content":[{"type":"text","text":"a"},{"type":"text","text":"b"}]}}]});
        assert_eq!(message_text(&b).as_deref(), Some("ab"));
    }

    #[test]
    fn truncates_on_char_boundary() {
        let s = "ããããã";
        assert!(truncate_chars(s, 2).starts_with("ãã\n"));
        assert_eq!(truncate_chars(s, 10), s);
    }
}
