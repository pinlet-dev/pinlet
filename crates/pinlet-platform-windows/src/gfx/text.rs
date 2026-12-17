use std::collections::VecDeque;

use pinlet_core::i18n::ResolvedLanguage;
use pinlet_ui::{RectF, TextAlign, TextStyle};
use windows::{
    core::{w, Error, Interface, Result, BOOL, PCWSTR},
    Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, E_FAIL, E_INVALIDARG, E_NOINTERFACE},
        Graphics::DirectWrite::{
            IDWriteFactory, IDWriteFactory6, IDWriteFontCollection, IDWriteTextFormat,
            IDWriteTextFormat3, DWRITE_AUTOMATIC_FONT_AXES_OPTICAL_SIZE,
            DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC, DWRITE_FONT_STRETCH_NORMAL,
            DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_HIT_TEST_METRICS,
            DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
            DWRITE_WORD_WRAPPING_WRAP,
        },
    },
};

/// Measured DirectWrite caret geometry and selection highlight rects for a live text editor.
#[derive(Clone, Debug, Default)]
pub(crate) struct LiveTextLayoutMetrics {
    pub caret_x: f32,
    pub caret_y: f32,
    pub caret_height: f32,
    pub text_height: f32,
    pub selection_rects: Vec<RectF>,
}

const FORMAT_LIMIT: usize = 64;
const VARIABLE_FAMILY: PCWSTR = w!("Segoe UI Variable");
const FALLBACK_FAMILY: PCWSTR = w!("Segoe UI");

#[derive(Clone, Copy, PartialEq)]
struct FormatKey {
    language: ResolvedLanguage,
    size: f32,
    weight: u16,
    align: TextAlign,
    wrap: bool,
}

/// Text formatting objects retained by a single UI-thread drawing surface.
pub(crate) struct TextCache {
    formats: VecDeque<(FormatKey, IDWriteTextFormat)>,
    collection: IDWriteFontCollection,
    family: PCWSTR,
    factory: IDWriteFactory,
}

impl TextCache {
    pub(crate) fn new(factory: &IDWriteFactory) -> Result<Self> {
        let collection = font_collection(factory)?;
        let mut index = 0;
        let mut exists = BOOL::default();
        // SAFETY: The font collection is live, the family name is terminated, and both outputs are writable.
        unsafe { collection.FindFamilyName(VARIABLE_FAMILY, &mut index, &mut exists) }?;
        Ok(Self {
            formats: VecDeque::new(),
            collection,
            family: if exists.as_bool() {
                VARIABLE_FAMILY
            } else {
                FALLBACK_FAMILY
            },
            factory: factory.clone(),
        })
    }

    pub(super) fn format(&mut self, style: &TextStyle) -> Result<IDWriteTextFormat> {
        if !style.size_dip.is_finite() || style.size_dip <= 0.0 {
            return Err(Error::new(
                E_INVALIDARG,
                "Text size must be positive and finite",
            ));
        }
        if !(1..=999).contains(&style.weight) {
            return Err(Error::new(
                E_INVALIDARG,
                "DirectWrite font weight is outside 1–999",
            ));
        }
        let key = FormatKey {
            language: crate::system::locale::resolved(),
            size: style.size_dip,
            weight: style.weight,
            align: style.align,
            wrap: style.wrap,
        };
        if let Some((_, format)) = self.formats.iter().find(|(cached, _)| *cached == key) {
            return Ok(format.clone());
        }

        let align = match style.align {
            TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let wrapping = if style.wrap {
            DWRITE_WORD_WRAPPING_WRAP
        } else {
            DWRITE_WORD_WRAPPING_NO_WRAP
        };
        let locale = crate::win_util::wstr::to_wide_nul(key.language.locale_tag())?;
        // SAFETY: The terminated family and locale buffers live through the call. The collection
        // and factory stay live, and the validated style supplies a finite positive DIP size.
        let format = unsafe {
            let format = self.factory.CreateTextFormat(
                self.family,
                &self.collection,
                DWRITE_FONT_WEIGHT(i32::from(style.weight)),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size_dip,
                PCWSTR(locale.as_ptr()),
            )?;
            format.SetTextAlignment(align)?;
            format.SetWordWrapping(wrapping)?;
            format
        };
        if self.family == VARIABLE_FAMILY {
            if let Ok(variable) = format.cast::<IDWriteTextFormat3>() {
                // SAFETY: The format is live and this documented axis flag enables optical sizing.
                unsafe { variable.SetAutomaticFontAxes(DWRITE_AUTOMATIC_FONT_AXES_OPTICAL_SIZE) }?;
            }
        }
        if self.formats.len() == FORMAT_LIMIT {
            self.formats.pop_front();
        }
        self.formats.push_back((key, format.clone()));
        Ok(format)
    }

    pub(super) fn measure(
        &mut self,
        text: &str,
        max_width: f32,
        style: &TextStyle,
    ) -> Result<(f32, f32)> {
        if text.is_empty() {
            return Ok((0.0, 0.0));
        }
        if max_width.is_nan() || max_width < 0.0 {
            return Err(Error::new(
                E_INVALIDARG,
                "Text layout width must be nonnegative",
            ));
        }
        let wide = encode_layout_text(text)?;
        let format = self.format(style)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: The length-checked UTF-16 slice and the format stay live through layout.
        // The layout constraints are nonnegative and the metrics output is writable.
        unsafe {
            let layout =
                self.factory
                    .CreateTextLayout(&wide, &format, max_width.min(f32::MAX), f32::MAX)?;
            layout.GetMetrics(&mut metrics)?;
        }
        Ok((metrics.widthIncludingTrailingWhitespace, metrics.height))
    }

    pub(super) fn measure_live_caret(
        &mut self,
        text: &str,
        max_width: f32,
        style: &TextStyle,
        sel_start_utf16: u32,
        sel_end_utf16: u32,
    ) -> Result<LiveTextLayoutMetrics> {
        let fallback_h = (style.size_dip * 1.25).max(12.0);
        if text.is_empty() {
            return Ok(LiveTextLayoutMetrics {
                caret_x: 0.0,
                caret_y: 0.0,
                caret_height: fallback_h,
                text_height: fallback_h,
                selection_rects: Vec::new(),
            });
        }
        if max_width.is_nan() || max_width < 0.0 {
            return Err(Error::new(
                E_INVALIDARG,
                "Text layout width must be nonnegative",
            ));
        }
        let wide = encode_layout_text(text)?;
        let format = self.format(style)?;
        let len_u32 = wide.len() as u32;
        let s0 = sel_start_utf16.min(len_u32);
        let s1 = sel_end_utf16.min(len_u32);

        let mut metrics = DWRITE_TEXT_METRICS::default();
        let mut caret_x = 0.0_f32;
        let mut caret_y = 0.0_f32;
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        let mut selection_rects = Vec::new();

        // SAFETY: UTF-16 slice, format, and output structs remain live through DirectWrite layout calls.
        unsafe {
            let layout = self.factory.CreateTextLayout(
                &wide,
                &format,
                max_width.clamp(1.0, f32::MAX),
                f32::MAX,
            )?;
            layout.GetMetrics(&mut metrics)?;
            layout.HitTestTextPosition(s1, false, &mut caret_x, &mut caret_y, &mut hit)?;

            if s0 != s1 {
                let lo = s0.min(s1);
                let span = s0.abs_diff(s1);
                let mut count = 0u32;
                let probe = layout.HitTestTextRange(lo, span, 0.0, 0.0, None, &mut count);
                let insufficient = ERROR_INSUFFICIENT_BUFFER.to_hresult();
                if (probe.is_ok() || probe.err().is_some_and(|e| e.code() == insufficient))
                    && count > 0
                {
                    let mut buf = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
                    let mut written = 0u32;
                    if layout
                        .HitTestTextRange(lo, span, 0.0, 0.0, Some(&mut buf), &mut written)
                        .is_ok()
                    {
                        for m in buf.into_iter().take(written as usize) {
                            if m.width > 0.0 && m.height > 0.0 {
                                selection_rects.push(RectF::new(m.left, m.top, m.width, m.height));
                            }
                        }
                    }
                }
            }
        }

        let caret_height = if hit.height.is_finite() && hit.height > 1.0 {
            hit.height
        } else {
            fallback_h
        };
        Ok(LiveTextLayoutMetrics {
            caret_x: if caret_x.is_finite() { caret_x } else { 0.0 },
            caret_y: if caret_y.is_finite() { caret_y } else { 0.0 },
            caret_height,
            text_height: metrics.height.max(fallback_h),
            selection_rects,
        })
    }
}

fn font_collection(factory: &IDWriteFactory) -> Result<IDWriteFontCollection> {
    match factory.cast::<IDWriteFactory6>() {
        Ok(modern) => {
            // SAFETY: This queries the installed typographic families. Downloadable fonts are excluded.
            let collection = unsafe {
                modern.GetSystemFontCollection(false, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)
            }?;
            Ok(collection.into())
        }
        Err(error) if error.code() == E_NOINTERFACE => {
            let mut collection = None;
            // SAFETY: The factory writes one optional owned COM interface to a live local.
            unsafe { factory.GetSystemFontCollection(&mut collection, false) }?;
            collection.ok_or_else(|| Error::new(E_FAIL, "DirectWrite returned no font collection"))
        }
        Err(error) => Err(error),
    }
}

pub(super) fn encode_layout_text(text: &str) -> Result<Vec<u16>> {
    // UTF-16 takes at most as many code units as the size of the UTF-8 input in bytes.
    if u32::try_from(text.len()).is_err() {
        return Err(Error::new(
            E_INVALIDARG,
            "DirectWrite input exceeds its text-length limit",
        ));
    }
    Ok(text.encode_utf16().collect())
}
