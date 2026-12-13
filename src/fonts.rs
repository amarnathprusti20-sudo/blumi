//! The fonts installed on this PC, for the Font setting, and the script that
//! puts the chosen font on web pages when that is turned on.

use std::sync::OnceLock;

use windows::Win32::Foundation::LPARAM;
use windows::Win32::Graphics::Gdi::{EnumFontFamiliesExW, GetDC, ReleaseDC, DEFAULT_CHARSET, LOGFONTW, TEXTMETRICW};

/// Every font family Windows knows, sorted, without the sideways "@" ones.
/// Read once: a font installed later shows after a restart.
pub fn installed() -> &'static [String] {
    static LIST: OnceLock<Vec<String>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut names: Vec<String> = Vec::new();
        unsafe extern "system" fn each(lf: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, out: LPARAM) -> i32 {
            let names = unsafe { &mut *(out.0 as *mut Vec<String>) };
            let face = unsafe { &(*lf).lfFaceName };
            let len = face.iter().position(|&c| c == 0).unwrap_or(face.len());
            let name = String::from_utf16_lossy(&face[..len]);
            if !name.is_empty() && !name.starts_with('@') {
                names.push(name);
            }
            1
        }
        unsafe {
            let dc = GetDC(None);
            let lf = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
            EnumFontFamiliesExW(dc, &lf, Some(each), LPARAM(&mut names as *mut Vec<String> as isize), 0);
            ReleaseDC(None, dc);
        }
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        names.into_iter().filter(|n| safe(n)).collect()
    })
}

/// A font name fit to put inside a CSS string: letters, digits and a few
/// marks, nothing that could end the string or the rule.
pub fn safe(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 64
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '&' | '+' | '(' | ')'))
}

/// The font chosen, if it is one this PC has; empty for Windows' own.
pub fn chosen(name: &str) -> &str {
    if safe(name) && installed().iter().any(|n| n == name) { name } else { "" }
}

/// Put the font on a page (or take it off, with an empty name). Icons,
/// code and symbols keep their own fonts, as most icon sets are fonts.
pub fn page_script(font: &str) -> String {
    let font = serde_json::Value::from(font);
    format!(
        r#"(function (f) {{
  const put = () => {{
    let s = document.getElementById('blumi-font');
    if (!f) {{ if (s) s.remove(); return; }}
    if (!s) {{ s = document.createElement('style'); s.id = 'blumi-font'; }}
    s.textContent = 'html body, html body *:not(i):not(svg):not(svg *):not(code):not(code *):not(pre):not(pre *):not(kbd):not(samp)'
      + ':not([class*="icon" i]):not([class*="material" i]):not([class*="fa-"]):not([class*="glyph" i]):not([class*="symbol" i]):not([class*="emoji" i])'
      + ' {{ font-family: "' + f + '", sans-serif !important; }}';
    if (!s.isConnected) (document.head || document.documentElement).append(s);
  }};
  if (document.documentElement) put(); else addEventListener('DOMContentLoaded', put);
  if (f) addEventListener('DOMContentLoaded', () => {{ const s = document.getElementById('blumi-font'); if (s && s.parentNode !== document.head && document.head) document.head.append(s); }});
}})({font});"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_could_break_out_are_refused() {
        assert!(safe("Playpen Sans"));
        assert!(safe("Segoe UI Variable Text"));
        assert!(!safe(""));
        assert!(!safe("a\"; } body { x"));
        assert!(!safe("a\\b"));
        assert!(!safe("x</style>"));
    }

    #[test]
    fn finds_fonts() {
        assert!(installed().iter().any(|n| n == "Arial"));
        assert_eq!(chosen("Not A Real Font 123"), "");
        assert_eq!(chosen("Arial"), "Arial");
    }
}
