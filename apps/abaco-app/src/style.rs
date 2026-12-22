// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the preferences change in the drawing of documents, code, figures and diagrams. The app
//! leaves it in the context at the start of a frame and the drawing code reads it from there, as
//! it does with egui's own style.

use abaco_app::highlight::Token;
use abaco_app::settings::{Drawing, HeightColours, LineColours, Settings};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Context, FontId, Id};
use nodalia_theme::engineering::{self as eng, Look};
use nodalia_theme::for_egui::color;

fn key() -> Id {
    Id::unique("abaco-drawing-style")
}

/// Use what `settings` say from now on.
pub fn set(ctx: &Context, settings: &Settings) {
    ctx.data_mut(|d| d.insert_temp(key(), settings.drawing));
}

pub fn get(ctx: &Context) -> Drawing {
    ctx.data(|d| d.get_temp(key())).unwrap_or_default()
}

fn scaled(mut font: FontId, percent: u16) -> FontId {
    font.size *= f32::from(percent) / 100.0;
    font
}

/// The face of scripts, the command window and the code cells of a notebook.
pub fn code_font(ctx: &Context) -> FontId {
    scaled(eng::value_font(), get(ctx).code_size)
}

/// The face of the formulas of a document.
pub fn formula_font(ctx: &Context) -> FontId {
    scaled(eng::value_font(), get(ctx).formula_size)
}

/// The face of the results of a document.
pub fn result_font(ctx: &Context) -> FontId {
    scaled(FontId::monospace(15.0), get(ctx).formula_size)
}

/// The colours series take in turn.
pub fn line_colour(look: &Look, set: LineColours, i: usize) -> Color32 {
    let p = &look.palette;
    match set {
        LineColours::Suite => {
            let all = [
                p.accent_default,
                p.status_danger_fg,
                p.status_success_fg,
                p.status_warning_fg,
                p.status_info_fg,
                p.text_secondary,
            ];
            color(all[i % all.len()])
        }
        // Okabe and Ito's set, told apart with any kind of colour vision.
        LineColours::Safe => {
            const ALL: [(u8, u8, u8); 6] = [
                (0, 114, 178),
                (230, 159, 0),
                (0, 158, 115),
                (204, 121, 167),
                (213, 94, 0),
                (86, 180, 233),
            ];
            let (r, g, b) = ALL[i % ALL.len()];
            Color32::from_rgb(r, g, b)
        }
        LineColours::Greys => {
            let far = [0.0, 0.45, 0.25, 0.6][i % 4];
            color(p.text_primary).lerp_to_gamma(color(p.control_field_bg), far)
        }
    }
}

/// The colour of a height, from 0 (lowest) to 1 (highest).
pub fn height_colour(look: &Look, map: HeightColours, t: f64) -> Color32 {
    let p = &look.palette;
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let stops: Vec<Color32> = match map {
        HeightColours::Suite => vec![
            color(p.status_info_fg),
            color(p.status_success_fg),
            color(p.status_warning_fg),
            color(p.status_danger_fg),
        ],
        HeightColours::Viridis => [
            [68, 1, 84],
            [59, 82, 139],
            [33, 145, 140],
            [94, 201, 98],
            [253, 231, 37],
        ]
        .map(rgb)
        .to_vec(),
        HeightColours::BlueRed => [
            [33, 102, 172],
            [146, 197, 222],
            [247, 247, 247],
            [244, 165, 130],
            [178, 24, 43],
        ]
        .map(rgb)
        .to_vec(),
        HeightColours::Greys => [[40, 40, 44], [235, 235, 238]].map(rgb).to_vec(),
    };
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let x = t * (stops.len() - 1) as f64;
    let i = (x.floor() as usize).min(stops.len() - 2);
    stops[i].lerp_to_gamma(stops[i + 1], (x - i as f64) as f32)
}

/// The colour of a part of a formula or of a script.
pub fn token_ink(look: &Look, token: Token) -> Color32 {
    let p = &look.palette;
    color(match token {
        Token::Comment => p.text_tertiary,
        Token::Number | Token::Name | Token::Space => p.text_primary,
        Token::Unit => p.accent_text,
        Token::Function => p.status_info_fg,
        Token::Keyword => p.status_warning_fg,
        Token::String => p.status_success_fg,
        Token::Punct => p.text_secondary,
    })
}

/// A script laid out for the editor, with its colours when `coloured`.
pub fn script_job(look: &Look, text: &str, font: &FontId, coloured: bool, wrap: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let format = |ink| TextFormat {
        font_id: font.clone(),
        color: ink,
        ..Default::default()
    };
    if !coloured {
        job.append(text, 0.0, format(color(look.palette.text_primary)));
        return job;
    }
    for (range, token) in abaco_app::highlight::script_tokens(text) {
        if let Some(piece) = text.get(range) {
            job.append(piece, 0.0, format(token_ink(look, token)));
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use nodalia_theme::{Accent, Mode};

    #[test]
    fn every_height_map_runs_from_one_end_to_another() {
        let look = Look::new(eng::palette(Mode::Light, Accent::Abaco));
        for map in HeightColours::ALL {
            let (low, high) = (
                height_colour(&look, map, 0.0),
                height_colour(&look, map, 1.0),
            );
            assert_ne!(low, high, "{map:?}");
            assert_eq!(height_colour(&look, map, f64::NAN), low, "{map:?}");
        }
    }

    #[test]
    fn neighbouring_series_never_share_a_colour() {
        let look = Look::new(eng::palette(Mode::Dark, Accent::Abaco));
        for set in LineColours::ALL {
            for i in 0..8 {
                assert_ne!(
                    line_colour(&look, set, i),
                    line_colour(&look, set, i + 1),
                    "{set:?} {i}"
                );
            }
        }
    }

    #[test]
    fn a_script_job_holds_the_text_exactly() {
        let look = Look::new(eng::palette(Mode::Light, Accent::Abaco));
        let text = "x = a' * 2; % año\nfprintf('%d\\n', x)\n";
        for coloured in [true, false] {
            let job = script_job(&look, text, &FontId::monospace(12.0), coloured, 900.0);
            assert_eq!(job.text, text);
        }
    }
}
