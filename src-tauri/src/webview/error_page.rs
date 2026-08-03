//! The in-app error page: what a tab shows when a page cannot be reached.
//!
//! WebKit's stock error page is a bare white sheet that clashes with the
//! shell and gives no way back. This one matches the app's dark chrome,
//! states the failing URL and the engine's reason, offers a retry link — and
//! features a dinosaur, because a browser that runs local Odoo instances
//! spends a lot of time staring at ports that are not up yet.

/// A few dinosaurs so consecutive failures don't feel like a broken record.
/// Plain ASCII on purpose: it must survive any font the webview falls back to.
const DINOS: &[(&str, &str)] = &[
    (
        r#"
                     __
                    / _)  *RAWR*
           _.----._/ /
          /         /
       __/ (  | (  |
      /__.-'|_|--|_|
"#,
        "This port is extinct. Or just not running yet.",
    ),
    (
        r#"
              __ __
             (o |_| o)
              |  ..  |      *sniff sniff*
          .-._|_|__|_|_.-.
         / . . . . . . . \
        |_|            |_|
"#,
        "I looked everywhere. There is no server here.",
    ),
    (
        r#"
            .-=-.          *stomp*
           /  !  \       *stomp*
     __   |  __   |
    / _)__/ (_/ \_|
   / /           \
  <_/_|_|-----|_|_|
"#,
        "404 million years and still no response.",
    ),
];

/// Renders the full error document for a failed load.
///
/// `uri` and `reason` are attacker-influenced (a hostile link controls both a
/// URL and, indirectly, engine error strings), so both are HTML-escaped
/// before interpolation.
pub fn render(uri: &str, reason: &str) -> String {
    let host = host_of(uri);
    // Deterministic pick: the same host keeps its dinosaur, which reads as
    // personality rather than randomness.
    let idx = uri.bytes().map(usize::from).sum::<usize>() % DINOS.len();
    let (art, quip) = DINOS[idx];

    let esc_uri = escape(uri);
    let esc_host = escape(&host);
    let esc_reason = escape(reason);
    let esc_art = escape(art);

    format!(
        r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<title>Can't reach {esc_host}</title>
<style>
  :root {{ color-scheme: dark; }}
  html, body {{
    margin: 0; height: 100%;
    background: #0f1115; color: #c9d1d9;
    font-family: monospace;
  }}
  .wrap {{
    min-height: 100%;
    display: flex; flex-direction: column;
    align-items: center; justify-content: center;
    gap: 12px; padding: 32px; box-sizing: border-box;
    text-align: center;
  }}
  pre.dino {{
    margin: 0; color: #7ee787;
    font-size: 14px; line-height: 1.25;
    text-align: left;
  }}
  h1 {{ margin: 8px 0 0; font-size: 18px; color: #e6edf3; }}
  .quip {{ margin: 0; color: #8b949e; }}
  .url {{
    margin: 8px 0 0; padding: 6px 12px;
    background: #161b22; border: 1px solid #30363d; border-radius: 6px;
    color: #79c0ff; word-break: break-all; max-width: 80ch;
  }}
  .reason {{ margin: 4px 0 0; font-size: 12px; color: #8b949e; }}
  a.retry {{
    margin-top: 16px; padding: 8px 20px;
    background: #238636; color: #ffffff; text-decoration: none;
    border-radius: 6px; font-weight: bold;
  }}
  a.retry:hover {{ background: #2ea043; }}
  .hint {{ margin-top: 12px; font-size: 12px; color: #6e7681; }}
</style>
</head>
<body>
  <div class="wrap">
    <pre class="dino">{esc_art}</pre>
    <h1>Can't reach {esc_host}</h1>
    <p class="quip">{quip}</p>
    <div class="url">{esc_uri}</div>
    <p class="reason">{esc_reason}</p>
    <a class="retry" href="{esc_uri}">Try again</a>
    <p class="hint">Running a local instance? Check that it's up and listening on this port.</p>
  </div>
</body>
</html>"#
    )
}

/// `host:port` of a URL, or the URL itself when it doesn't parse.
fn host_of(uri: &str) -> String {
    url::Url::parse(uri)
        .ok()
        .and_then(|u| {
            u.host_str().map(|h| match u.port() {
                Some(p) => format!("{h}:{p}"),
                None => h.to_string(),
            })
        })
        .unwrap_or_else(|| uri.to_string())
}

/// Minimal HTML escaping for text and attribute positions.
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_cannot_inject_markup() {
        let page = render("http://localhost:1/<script>alert(1)</script>", "boom");
        assert!(!page.contains("<script>alert(1)</script>"));
        assert!(page.contains("&lt;script&gt;"));
    }

    #[test]
    fn shows_host_and_reason() {
        let page = render("http://localhost:9019/odoo", "Could not connect");
        assert!(page.contains("Can't reach localhost:9019"));
        assert!(page.contains("Could not connect"));
        assert!(page.contains("Try again"));
    }

    #[test]
    fn every_dino_is_reachable_and_render_never_panics() {
        for i in 0..(DINOS.len() * 3) {
            let uri = format!("http://h{i}/");
            let _ = render(&uri, "err");
        }
    }

    #[test]
    fn same_host_keeps_its_dinosaur() {
        let a = render("http://localhost:9019/a", "x");
        let b = render("http://localhost:9019/a", "y");
        let art = |p: &str| {
            p.split("<pre class=\"dino\">")
                .nth(1)
                .unwrap()
                .split("</pre>")
                .next()
                .unwrap()
                .to_string()
        };
        assert_eq!(art(&a), art(&b));
    }
}
