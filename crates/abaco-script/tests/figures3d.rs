// SPDX-License-Identifier: MIT OR Apache-2.0
//! Parametric surfaces and the SVG export of 3-D figures.

use abaco_script::plotmath::{ranges_3d, surface_quads, Camera, Projection};
use abaco_script::svg::figure_svg;
use abaco_script::Interp;

const SPHERE: &str = "[th, ph] = meshgrid(linspace(0, 2*pi, 25), linspace(0, pi, 13));\n\
     X = sin(ph).*cos(th); Y = sin(ph).*sin(th); Z = cos(ph);\n\
     surf(X, Y, Z); axis equal;";

#[test]
fn a_sphere_keeps_its_own_vertex_coordinates() {
    let mut i = Interp::new();
    i.run(SPHERE).unwrap();
    let ax = i.figures.cur().ax().clone();
    let s = &ax.surfaces[0];
    assert_eq!((s.x.len(), s.y.len()), (25, 13));
    assert_eq!(s.xg.len(), 25 * 13);
    assert_eq!(s.yg.len(), 25 * 13);
    // The vertex at theta = pi/2 (column 6), phi = pi/2 (row 6) is (0, 1, 0).
    let (x, y) = (s.x_at(6, 6).unwrap(), s.y_at(6, 6).unwrap());
    assert!(x.abs() < 1e-12 && (y - 1.0).abs() < 1e-12, "{x} {y}");
    // The cube is the unit sphere's bounding box, made equal by `axis equal`.
    let cube = ranges_3d(&ax).unwrap();
    for r in cube {
        assert!((r.hi - r.lo - 2.0).abs() < 1e-9, "{r:?}");
        assert!(((r.lo + r.hi) / 2.0).abs() < 1e-9);
    }
}

#[test]
fn a_torus_is_a_closed_surface_whose_cells_cover_both_sides() {
    let mut i = Interp::new();
    i.run(
        "[u, v] = meshgrid(linspace(0, 2*pi, 31), linspace(0, 2*pi, 17));\n\
         X = (2 + cos(v)).*cos(u); Y = (2 + cos(v)).*sin(u); Z = sin(v); surf(X, Y, Z);",
    )
    .unwrap();
    let ax = i.figures.cur().ax().clone();
    let cube = ranges_3d(&ax).unwrap();
    // R + r = 3 in x and y, r = 1 in z.
    assert!((cube[0].hi - 3.0).abs() < 1e-9 && (cube[0].lo + 3.0).abs() < 1e-9);
    assert!((cube[2].hi - 1.0).abs() < 1e-9);
    let proj = Projection::fit(Camera::default(), 0.0, 0.0, 400.0, 300.0);
    let quads = surface_quads(&ax.surfaces[0], &cube, &proj);
    assert_eq!(quads.len(), 30 * 16);
    assert!(
        quads.windows(2).all(|w| w[0].depth >= w[1].depth),
        "far to near"
    );
}

#[test]
fn vector_axes_and_a_mismatched_matrix_still_take_the_rectilinear_path() {
    let mut i = Interp::new();
    i.run("surf(1:4, 1:3, magic(4)(1:3, :));").unwrap();
    let s = i.figures.cur().ax().surfaces[0].clone();
    assert!(s.xg.is_empty() && s.yg.is_empty());
    // A matrix X of the wrong shape is an error that names the sizes, not a silent truncation.
    let e = i
        .run("surf(ones(3, 3), ones(3, 3), ones(4, 4));")
        .unwrap_err();
    assert!(e.to_string().contains("grid coordinates"), "{e}");
    // Heat maps stay on the first row / column of a meshgrid, as before.
    i.run("[X, Y] = meshgrid(1:4, 1:3); imagesc(X, Y, X + Y);")
        .unwrap();
    let s = i.figures.cur().ax().surfaces[0].clone();
    assert!(s.xg.is_empty() && s.flat);
}

#[test]
fn non_finite_vertices_leave_holes_instead_of_poisoning_the_figure() {
    let mut i = Interp::new();
    i.run("[X, Y] = meshgrid(1:5, 1:5); Z = X + Y; Z(3, 3) = NaN; X(2, 2) = Inf; surf(X, Y, Z);")
        .unwrap();
    let ax = i.figures.cur().ax().clone();
    let cube = ranges_3d(&ax).unwrap();
    let proj = Projection::fit(Camera::default(), 0.0, 0.0, 400.0, 300.0);
    let quads = surface_quads(&ax.surfaces[0], &cube, &proj);
    // 16 cells; the NaN touches 4 and the infinite x touches 4, and one cell has both.
    assert_eq!(quads.len(), 16 - 7);
    let svg = figure_svg(i.figures.cur(), 640, 480);
    assert!(!svg.contains("NaN") && !svg.contains("inf"));
}

#[test]
fn a_3d_figure_exports_to_svg_with_cells_lines_and_labels() {
    let mut i = Interp::new();
    i.run(&format!(
        "{SPHERE}\nhold on; t = linspace(0, 2*pi, 50); plot3(1.5*cos(t), 1.5*sin(t), 0*t, 'r');\n\
         xlabel('x'); ylabel('y'); zlabel('z'); title('globo');"
    ))
    .unwrap();
    let svg = figure_svg(i.figures.cur(), 640, 480);
    assert_eq!(svg.matches("<polygon").count(), 24 * 12);
    // The ring is sorted among the cells, so it is drawn as 49 pieces after the cube's 12 edges.
    assert_eq!(svg.matches("<polyline").count(), 0);
    assert!(svg.contains("globo"));
    assert_eq!(svg.matches("<line ").count(), 12 + 49);
    assert!(!svg.contains("not exported"));
    // Well formed: every opened element is closed.
    assert_eq!(svg.matches("<svg").count(), 1);
    assert!(svg.trim_end().ends_with("</svg>"));
}

#[test]
fn view_changes_the_picture_and_rejects_nonsense() {
    let mut i = Interp::new();
    i.run(SPHERE).unwrap();
    let a = figure_svg(i.figures.cur(), 500, 400);
    i.run("view(30, 60);").unwrap();
    let b = figure_svg(i.figures.cur(), 500, 400);
    assert_ne!(a, b);
    assert_eq!(i.figures.cur().ax().view, Some((30.0, 60.0)));
    i.run("view(2);").unwrap();
    assert_eq!(i.figures.cur().ax().view, Some((0.0, 90.0)));
    assert!(i.run("view(0, 120);").is_err());
    assert!(i.run("view(NaN, 10);").is_err());
}

#[test]
fn a_huge_grid_is_thinned_to_a_bounded_document() {
    let mut i = Interp::new();
    i.run("[X, Y] = meshgrid(linspace(-1, 1, 400)); surf(X, Y, X.*Y);")
        .unwrap();
    let svg = figure_svg(i.figures.cur(), 640, 480);
    let cells = svg.matches("<polygon").count();
    assert!(cells > 1_000 && cells <= 40_000, "{cells}");
}

#[test]
fn a_line_behind_a_surface_is_sorted_among_its_cells() {
    use abaco_script::plotmath::{lines_meet_surface, scene_items, Item};
    let mut i = Interp::new();
    i.run(&format!(
        "{SPHERE}\nhold on; t = linspace(0, 2*pi, 50); plot3(3*cos(t), 3*sin(t), 0*t);"
    ))
    .unwrap();
    let ax = i.figures.cur().ax().clone();
    assert!(lines_meet_surface(&ax));
    let cube = ranges_3d(&ax).unwrap();
    let proj = Projection::fit(Camera::default(), 0.0, 0.0, 400.0, 300.0);
    let items = scene_items(&ax, &cube, &proj);
    assert_eq!(
        items
            .iter()
            .filter(|i| matches!(i, Item::Segment { .. }))
            .count(),
        49
    );
    assert!(items.windows(2).all(|w| w[0].depth() >= w[1].depth()));
    // The far half of the ring is drawn before the nearest cell, the near half after it.
    let first_cell = items
        .iter()
        .position(|i| matches!(i, Item::Cell(_)))
        .unwrap();
    let last_cell = items
        .iter()
        .rposition(|i| matches!(i, Item::Cell(_)))
        .unwrap();
    assert!(first_cell > 0 && last_cell < items.len() - 1);
    // Without a surface the lines are not sorted.
    let mut j = Interp::new();
    j.run("plot3(1:3, 1:3, 1:3);").unwrap();
    assert!(!lines_meet_surface(j.figures.cur().ax()));
}
