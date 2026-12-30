//! Windows theme colours in 0x00RRGGBB DIB order.
use super::*;
use windows_sys::Win32::{
    Graphics::Dwm::*,
    System::Registry::*,
    UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
};
#[derive(Default, Clone, Copy)]
pub struct Theme {
    pub hc: bool,
    pub transparency: bool,
    pub colors: [u32; 17],
}
pub fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
#[inline]
pub fn blend(a: u32, b: u32, alpha: u32) -> u32 {
    let rb = (((a & 0xff00ff) * alpha + (b & 0xff00ff) * (256 - alpha)) >> 8) & 0xff00ff;
    rb | ((((a & 0xff00) * alpha + (b & 0xff00) * (256 - alpha)) >> 8) & 0xff00)
}
unsafe fn preference(path: *const u16, key: *const u16) -> Option<u32> {
    let mut value = 0u32;
    (RegGetValueW(HKEY_CURRENT_USER, path, key, RRF_RT_REG_DWORD, null_mut(), (&mut value as *mut u32).cast(), &mut 4) == 0).then_some(value)
}
impl Theme {
    pub unsafe fn load(hwnd: HWND, dark: bool) -> Self {
        let personalize = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let light = preference(personalize, w!("SystemUsesLightTheme")) == Some(1) && !dark;
        let transparency = preference(personalize, w!("EnableTransparency")) != Some(0);
        let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        let hc = SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&mut hc as *mut HIGHCONTRASTW).cast(), 0) != 0 && hc.dwFlags & HCF_HIGHCONTRASTON != 0;
        let colors = if hc {
            [
                COLOR_WINDOW,
                COLOR_BTNFACE,
                COLOR_BTNFACE,
                COLOR_HIGHLIGHT,
                COLOR_BTNSHADOW,
                COLOR_WINDOWTEXT,
                COLOR_WINDOWTEXT,
                COLOR_GRAYTEXT,
                COLOR_GRAYTEXT,
                COLOR_HIGHLIGHT,
                COLOR_HIGHLIGHT,
                COLOR_WINDOWTEXT,
                COLOR_BTNFACE,
                COLOR_WINDOWTEXT,
                COLOR_WINDOWTEXT,
                COLOR_BTNFACE,
                COLOR_HIGHLIGHTTEXT,
            ]
            .map(|i| rgb(GetSysColor(i)))
        } else {
            let a = preference(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor")).map(rgb).unwrap_or(0x7aa2f7);
            let [base, surface, raised, hover, border, strong, text, muted, dim, green, yellow, red, on] = if light {
                [0xf6f6f8, 0xfafbfc, 0xffffff, 0xe9edf2, 0xe0e3e7, 0xd3d6db, 0x15181b, 0x58616d, 0x707783, 0x107c41, 0x925800, 0xc42b1c, 0xffffff]
            } else {
                [0x15181b, 0x232629, 0x24272b, 0x32363a, 0x303337, 0x44484e, 0xf6f6f8, 0xb1b4b8, 0x9ca3af, 0x6ccb5f, 0xfce100, 0xff99a4, 0x101114]
            };
            [base, surface, raised, hover, border, strong, text, muted, dim, a, blend(a, base, 34), green, blend(green, base, 40), yellow, red, blend(red, base, 40), on]
        };
        if !hwnd.is_null() {
            for (attr, v) in [(20, u32::from(!light)), (33, if hc { 2 } else { 1 }), (34, if hc { rgb(colors[4]) } else { 0xfffffffe }), (38, 1)] {
                DwmSetWindowAttribute(hwnd, attr, (&v as *const u32).cast(), 4);
            }
        }
        Self { hc, colors, transparency }
    }
}
