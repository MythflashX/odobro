//! The in-app error page: what a tab shows when a page cannot be reached.
//!
//! WebKit's stock error page is a bare white sheet that clashes with the
//! shell and gives no way back. This one matches the app's dark chrome,
//! states the failing URL and the engine's reason, offers a retry link — and
//! features a kaomoji, because a browser that runs local Odoo instances
//! spends a lot of time staring at ports that are not up yet.

/// A few faces so consecutive failures don't feel like a broken record.
const FACES: &[(&str, &str)] = &[
    ("OwO", "What's this? No server?"),
    ("(╯°□°)╯︵ ┻━┻", "Connection refused. Table flipped."),
    ("(｡•́︿•̀｡)", "I reached out. Nobody answered."),
    ("¯\\_(ツ)_/¯", "It's just not there."),
    ("(⊙_⊙;)", "The port stared back. Nothing behind it."),
    ("UwU", "still no server tho"),
    ("ʕ•ᴥ•ʔ", "Bear with me — this server is down."),
];

/// Renders the full error document for a failed load.
///
/// `uri` and `reason` are attacker-influenced (a hostile link controls both a
/// URL and, indirectly, engine error strings), so both are HTML-escaped
/// before interpolation.
pub fn render(uri: &str, reason: &str) -> String {
    let host = host_of(uri);
    // Deterministic pick: the same host keeps its face, which reads as
    // personality rather than randomness.
    let idx = uri.bytes().map(usize::from).sum::<usize>() % FACES.len();
    let (art, quip) = FACES[idx];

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
  /* The shell's palette, restated literally. This page is loaded into a
     content webview, so it reaches neither the chrome's custom properties nor
     its bundled fonts — the values have to be duplicated here, and they must
     be kept in step with `src/styles/globals.css` by hand. It previously
     shipped GitHub's dark palette, green button and all, which is the most
     visible surface in the app that was not part of the design system. */
  :root {{ color-scheme: dark; }}
  html, body {{
    margin: 0; height: 100%;
    background: #090A0C; color: #9298A1;
    font-family: ui-sans-serif, system-ui, "Segoe UI", Roboto, sans-serif;
  }}
  .wrap {{
    min-height: 100%;
    display: flex; flex-direction: column;
    align-items: center; justify-content: center;
    gap: 12px; padding: 32px; box-sizing: border-box;
    text-align: center;
  }}
  /* Muted, not coloured. A failure is not a status worth spending an accent
     on, and the face is the largest thing on the page. */
  .face {{
    margin: 0; color: #555B64;
    font-size: 56px; line-height: 1.2;
    white-space: nowrap;
  }}
  h1 {{
    margin: 8px 0 0; font-size: 18px; font-weight: 600;
    letter-spacing: -0.015em; color: #F2F2F2;
  }}
  .quip {{ margin: 0; color: #9298A1; }}
  /* The address is machine data, so it is mono and neutral. Deliberately not
     cyan: cyan means reachable, and this page exists because it is not. */
  .url {{
    margin: 8px 0 0; padding: 6px 12px;
    background: #121418; border: 1px solid #292D34; border-radius: 3px;
    color: #F2F2F2; word-break: break-all; max-width: 80ch;
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 12px;
  }}
  .reason {{ margin: 4px 0 0; font-size: 12px; color: #555B64; }}
  a.retry {{
    margin-top: 16px; padding: 8px 20px;
    background: #FF304F; color: #FFFFFF; text-decoration: none;
    border-radius: 3px; font-weight: 600; font-size: 13px;
  }}
  a.retry:hover {{ background: #FF4A64; }}
  .hint {{ margin-top: 12px; font-size: 12px; color: #555B64; }}
</style>
</head>
<body>
  <div class="wrap">
    <div class="face">{esc_art}</div>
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
    fn every_face_is_reachable_and_render_never_panics() {
        for i in 0..(FACES.len() * 3) {
            let uri = format!("http://h{i}/");
            let _ = render(&uri, "err");
        }
    }

    #[test]
    fn same_host_keeps_its_face() {
        let a = render("http://localhost:9019/a", "x");
        let b = render("http://localhost:9019/a", "y");
        let face = |p: &str| {
            p.split("<div class=\"face\">")
                .nth(1)
                .unwrap()
                .split("</div>")
                .next()
                .unwrap()
                .to_string()
        };
        assert_eq!(face(&a), face(&b));
    }
}
