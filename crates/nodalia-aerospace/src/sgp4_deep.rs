// SPDX-License-Identifier: MIT OR Apache-2.0
//! The deep-space part of SDP4: the secular and periodic effects of the Sun and the Moon and the
//! resonance terms of 12-hour and 24-hour orbits, for objects whose period is 225 minutes or more.
//! It follows the model of Hoots and Roehrich, *Spacetrack Report No. 3* (1980), as corrected and
//! reorganised in Vallado, Crawford, Hujsak and Kelso, *Revisiting Spacetrack Report #3* (2006).
//! Everything is in Earth radii and minutes, as in the near-Earth model, and the integration of
//! the resonance terms restarts from the epoch at every call so a propagation never depends on
//! the calls made before it.

use crate::error::{AeroError, Result};
use std::f64::consts::{PI, TAU};

const ZES: f64 = 0.016_75;
const ZEL: f64 = 0.054_90;
const ZNS: f64 = 1.194_59e-5;
const ZNL: f64 = 1.583_521_8e-4;
const C1SS: f64 = 2.986_479_7e-6;
const C1L: f64 = 4.796_806_5e-7;
const ZSINIS: f64 = 0.397_854_16;
const ZCOSIS: f64 = 0.917_448_67;
const ZCOSGS: f64 = 0.194_590_5;
const ZSINGS: f64 = -0.980_884_58;
const Q22: f64 = 1.789_167_9e-6;
const Q31: f64 = 2.146_074_8e-6;
const Q33: f64 = 2.212_301_5e-7;
const ROOT22: f64 = 1.789_167_9e-6;
const ROOT32: f64 = 3.739_379_2e-7;
const ROOT44: f64 = 7.363_695_3e-9;
const ROOT52: f64 = 1.142_863_9e-7;
const ROOT54: f64 = 2.176_580_3e-9;
/// Earth's rotation rate, rad/min.
const RPTIM: f64 = 4.375_269_088_011_3e-3;
const FASX2: f64 = 0.131_309_08;
const FASX4: f64 = 2.884_319_8;
const FASX6: f64 = 0.374_480_87;
const G22: f64 = 5.768_639_6;
const G32: f64 = 0.952_408_98;
const G44: f64 = 1.801_499_8;
const G52: f64 = 1.050_833_0;
const G54: f64 = 4.410_889_8;
const STEP: f64 = 720.0;
const STEP2: f64 = 259_200.0;
/// The most integration steps one call may take (about 1.4 million years at 720 min a step).
const MAX_STEPS: usize = 1_000_000;

/// The elements and rates the deep-space initialisation needs.
pub(crate) struct DeepInput {
    /// Epoch as a Julian date.
    pub epoch_jd: f64,
    pub ecco: f64,
    pub argpo: f64,
    pub inclo: f64,
    pub nodeo: f64,
    /// Mean motion with the Kozai correction removed, rad/min.
    pub no: f64,
    pub mo: f64,
    pub mdot: f64,
    pub argpdot: f64,
    pub nodedot: f64,
    pub xke: f64,
}

/// Greenwich sidereal time at a UT1 Julian date, the way the SGP4 model computes it.
fn gstime(jd: f64) -> f64 {
    let t = (jd - 2_451_545.0) / 36_525.0;
    let s = -6.2e-6 * t * t * t
        + 0.093_104 * t * t
        + (876_600.0 * 3600.0 + 8_640_184.812_866) * t
        + 67_310.548_41;
    (s * (PI / 180.0) / 240.0) % TAU
}

/// The coefficients of the lunar-solar periodic terms.
#[derive(Debug, Clone, Default)]
struct Periodics {
    e3: f64,
    ee2: f64,
    se2: f64,
    se3: f64,
    sgh2: f64,
    sgh3: f64,
    sgh4: f64,
    sh2: f64,
    sh3: f64,
    si2: f64,
    si3: f64,
    sl2: f64,
    sl3: f64,
    sl4: f64,
    xgh2: f64,
    xgh3: f64,
    xgh4: f64,
    xh2: f64,
    xh3: f64,
    xi2: f64,
    xi3: f64,
    xl2: f64,
    xl3: f64,
    xl4: f64,
    zmol: f64,
    zmos: f64,
}

/// The six lunar-solar quantities `dscom` hands to `dsinit`.
#[derive(Default)]
struct Common {
    s1: f64,
    s2: f64,
    s3: f64,
    s4: f64,
    s5: f64,
    ss1: f64,
    ss2: f64,
    ss3: f64,
    ss4: f64,
    ss5: f64,
    sz1: f64,
    sz3: f64,
    sz11: f64,
    sz13: f64,
    sz21: f64,
    sz23: f64,
    sz31: f64,
    sz33: f64,
    z1: f64,
    z3: f64,
    z11: f64,
    z13: f64,
    z21: f64,
    z23: f64,
    z31: f64,
    z33: f64,
}

/// The deep-space model of one element set.
#[derive(Debug, Clone)]
pub(crate) struct DeepSpace {
    p: Periodics,
    /// 0: none, 1: 24-hour resonance, 2: 12-hour resonance.
    irez: u8,
    d2201: f64,
    d2211: f64,
    d3210: f64,
    d3222: f64,
    d4410: f64,
    d4422: f64,
    d5220: f64,
    d5232: f64,
    d5421: f64,
    d5433: f64,
    dedt: f64,
    didt: f64,
    dmdt: f64,
    dnodt: f64,
    domdt: f64,
    del1: f64,
    del2: f64,
    del3: f64,
    xfact: f64,
    xlamo: f64,
    gsto: f64,
    argpo: f64,
    argpdot: f64,
    no: f64,
}

/// `dscom`: the lunar-solar geometry at the epoch.
fn dscom(inp: &DeepInput) -> (Periodics, Common) {
    let (nm, em) = (inp.no, inp.ecco);
    let (snodm, cnodm) = inp.nodeo.sin_cos();
    let (sinomm, cosomm) = inp.argpo.sin_cos();
    let (sinim, cosim) = inp.inclo.sin_cos();
    let emsq = em * em;
    let betasq = 1.0 - emsq;
    let rtemsq = betasq.sqrt();
    // Days since 1899 December 31, 12h (the epoch of the lunar-solar series).
    let day = inp.epoch_jd - 2_415_020.0;
    let xnodce = (4.523_602_0 - 9.242_202_9e-4 * day) % TAU;
    let (stem, ctem) = xnodce.sin_cos();
    let zcosil = 0.913_751_64 - 0.035_680_96 * ctem;
    let zsinil = (1.0 - zcosil * zcosil).sqrt();
    let zsinhl = 0.089_683_511 * stem / zsinil;
    let zcoshl = (1.0 - zsinhl * zsinhl).sqrt();
    let gam = 5.835_151_4 + 0.001_944_368_0 * day;
    let zx = 0.397_854_16 * stem / zsinil;
    let zy = zcoshl * ctem + 0.917_448_67 * zsinhl * stem;
    let zx = gam + zx.atan2(zy) - xnodce;
    let (zsingl, zcosgl) = zx.sin_cos();

    let mut c = Common::default();
    let mut p = Periodics::default();
    let (mut zcosg, mut zsing, mut zcosi, mut zsini) = (ZCOSGS, ZSINGS, ZCOSIS, ZSINIS);
    let (mut zcosh, mut zsinh) = (cnodm, snodm);
    let mut cc = C1SS;
    let xnoi = 1.0 / nm;
    for lsflg in 1..=2 {
        let a1 = zcosg * zcosh + zsing * zcosi * zsinh;
        let a3 = -zsing * zcosh + zcosg * zcosi * zsinh;
        let a7 = -zcosg * zsinh + zsing * zcosi * zcosh;
        let a8 = zsing * zsini;
        let a9 = zsing * zsinh + zcosg * zcosi * zcosh;
        let a10 = zcosg * zsini;
        let a2 = cosim * a7 + sinim * a8;
        let a4 = cosim * a9 + sinim * a10;
        let a5 = -sinim * a7 + cosim * a8;
        let a6 = -sinim * a9 + cosim * a10;
        let x1 = a1 * cosomm + a2 * sinomm;
        let x2 = a3 * cosomm + a4 * sinomm;
        let x3 = -a1 * sinomm + a2 * cosomm;
        let x4 = -a3 * sinomm + a4 * cosomm;
        let x5 = a5 * sinomm;
        let x6 = a6 * sinomm;
        let x7 = a5 * cosomm;
        let x8 = a6 * cosomm;
        let z31 = 12.0 * x1 * x1 - 3.0 * x3 * x3;
        let z32 = 24.0 * x1 * x2 - 6.0 * x3 * x4;
        let z33 = 12.0 * x2 * x2 - 3.0 * x4 * x4;
        let z1 = 3.0 * (a1 * a1 + a2 * a2) + z31 * emsq;
        let z2 = 6.0 * (a1 * a3 + a2 * a4) + z32 * emsq;
        let z3 = 3.0 * (a3 * a3 + a4 * a4) + z33 * emsq;
        let z11 = -6.0 * a1 * a5 + emsq * (-24.0 * x1 * x7 - 6.0 * x3 * x5);
        let z12 = -6.0 * (a1 * a6 + a3 * a5)
            + emsq * (-24.0 * (x2 * x7 + x1 * x8) - 6.0 * (x3 * x6 + x4 * x5));
        let z13 = -6.0 * a3 * a6 + emsq * (-24.0 * x2 * x8 - 6.0 * x4 * x6);
        let z21 = 6.0 * a2 * a5 + emsq * (24.0 * x1 * x5 - 6.0 * x3 * x7);
        let z22 = 6.0 * (a4 * a5 + a2 * a6)
            + emsq * (24.0 * (x2 * x5 + x1 * x6) - 6.0 * (x4 * x7 + x3 * x8));
        let z23 = 6.0 * a4 * a6 + emsq * (24.0 * x2 * x6 - 6.0 * x4 * x8);
        let z1 = z1 + z1 + betasq * z31;
        let z2 = z2 + z2 + betasq * z32;
        let z3 = z3 + z3 + betasq * z33;
        let s3 = cc * xnoi;
        let s2 = -0.5 * s3 / rtemsq;
        let s4 = s3 * rtemsq;
        let s1 = -15.0 * em * s4;
        let s5 = x1 * x3 + x2 * x4;
        let s6 = x2 * x3 + x1 * x4;
        let s7 = x2 * x4 - x1 * x3;
        if lsflg == 1 {
            // The solar terms are kept; the same code then runs again for the Moon.
            c.ss1 = s1;
            c.ss2 = s2;
            c.ss3 = s3;
            c.ss4 = s4;
            c.ss5 = s5;
            c.sz1 = z1;
            c.sz3 = z3;
            c.sz11 = z11;
            c.sz13 = z13;
            c.sz21 = z21;
            c.sz23 = z23;
            c.sz31 = z31;
            c.sz33 = z33;
            p.se2 = 2.0 * s1 * s6;
            p.se3 = 2.0 * s1 * s7;
            p.si2 = 2.0 * s2 * z12;
            p.si3 = 2.0 * s2 * (z13 - z11);
            p.sl2 = -2.0 * s3 * z2;
            p.sl3 = -2.0 * s3 * (z3 - z1);
            p.sl4 = -2.0 * s3 * (-21.0 - 9.0 * emsq) * ZES;
            p.sgh2 = 2.0 * s4 * z32;
            p.sgh3 = 2.0 * s4 * (z33 - z31);
            p.sgh4 = -18.0 * s4 * ZES;
            p.sh2 = -2.0 * s2 * z22;
            p.sh3 = -2.0 * s2 * (z23 - z21);
            zcosg = zcosgl;
            zsing = zsingl;
            zcosi = zcosil;
            zsini = zsinil;
            zcosh = zcoshl * cnodm + zsinhl * snodm;
            zsinh = snodm * zcoshl - cnodm * zsinhl;
            cc = C1L;
        } else {
            c.s1 = s1;
            c.s2 = s2;
            c.s3 = s3;
            c.s4 = s4;
            c.s5 = s5;
            c.z1 = z1;
            c.z3 = z3;
            c.z11 = z11;
            c.z13 = z13;
            c.z21 = z21;
            c.z23 = z23;
            c.z31 = z31;
            c.z33 = z33;
            p.ee2 = 2.0 * s1 * s6;
            p.e3 = 2.0 * s1 * s7;
            p.xi2 = 2.0 * s2 * z12;
            p.xi3 = 2.0 * s2 * (z13 - z11);
            p.xl2 = -2.0 * s3 * z2;
            p.xl3 = -2.0 * s3 * (z3 - z1);
            p.xl4 = -2.0 * s3 * (-21.0 - 9.0 * emsq) * ZEL;
            p.xgh2 = 2.0 * s4 * z32;
            p.xgh3 = 2.0 * s4 * (z33 - z31);
            p.xgh4 = -18.0 * s4 * ZEL;
            p.xh2 = -2.0 * s2 * z22;
            p.xh3 = -2.0 * s2 * (z23 - z21);
        }
    }
    p.zmol = (4.719_967_2 + 0.229_971_50 * day - gam) % TAU;
    p.zmos = (6.256_583_7 + 0.017_201_977 * day) % TAU;
    (p, c)
}

/// The periodic changes `(pe, pinc, pl, pgh, ph)` of the lunar-solar terms at `t` minutes.
fn periodic_deltas(p: &Periodics, t: f64) -> [f64; 5] {
    let zm = p.zmos + ZNS * t;
    let zf = zm + 2.0 * ZES * zm.sin();
    let sinzf = zf.sin();
    let f2 = 0.5 * sinzf * sinzf - 0.25;
    let f3 = -0.5 * sinzf * zf.cos();
    let ses = p.se2 * f2 + p.se3 * f3;
    let sis = p.si2 * f2 + p.si3 * f3;
    let sls = p.sl2 * f2 + p.sl3 * f3 + p.sl4 * sinzf;
    let sghs = p.sgh2 * f2 + p.sgh3 * f3 + p.sgh4 * sinzf;
    let shs = p.sh2 * f2 + p.sh3 * f3;
    let zm = p.zmol + ZNL * t;
    let zf = zm + 2.0 * ZEL * zm.sin();
    let sinzf = zf.sin();
    let f2 = 0.5 * sinzf * sinzf - 0.25;
    let f3 = -0.5 * sinzf * zf.cos();
    let sel = p.ee2 * f2 + p.e3 * f3;
    let sil = p.xi2 * f2 + p.xi3 * f3;
    let sll = p.xl2 * f2 + p.xl3 * f3 + p.xl4 * sinzf;
    let sghl = p.xgh2 * f2 + p.xgh3 * f3 + p.xgh4 * sinzf;
    let shll = p.xh2 * f2 + p.xh3 * f3;
    [ses + sel, sis + sil, sls + sll, sghs + sghl, shs + shll]
}

/// The state the periodic terms act on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mean {
    pub e: f64,
    pub inc: f64,
    pub node: f64,
    pub argp: f64,
    pub m: f64,
}

impl DeepSpace {
    /// `dscom`, `dpper` at the epoch and `dsinit`.
    pub(crate) fn new(inp: &DeepInput) -> Self {
        let (p, c) = dscom(inp);

        let (sinim, cosim) = inp.inclo.sin_cos();
        let (nm, ecco) = (inp.no, inp.ecco);
        let emsq = ecco * ecco;
        let xpidot = inp.argpdot + inp.nodedot;
        let near_polar = inp.inclo < 5.235_987_7e-2 || inp.inclo > PI - 5.235_987_7e-2;

        let mut irez = 0u8;
        if nm < 0.005_235_987_7 && nm > 0.003_490_658_5 {
            irez = 1;
        }
        if (8.26e-3..=9.24e-3).contains(&nm) && ecco >= 0.5 {
            irez = 2;
        }
        // Solar terms.
        let ses = c.ss1 * ZNS * c.ss5;
        let sis = c.ss2 * ZNS * (c.sz11 + c.sz13);
        let sls = -ZNS * c.ss3 * (c.sz1 + c.sz3 - 14.0 - 6.0 * emsq);
        let sghs = c.ss4 * ZNS * (c.sz31 + c.sz33 - 6.0);
        let mut shs = -ZNS * c.ss2 * (c.sz21 + c.sz23);
        if near_polar {
            shs = 0.0;
        }
        if sinim != 0.0 {
            shs /= sinim;
        }
        let sgs = sghs - cosim * shs;
        // Lunar terms.
        let dedt = ses + c.s1 * ZNL * c.s5;
        let didt = sis + c.s2 * ZNL * (c.z11 + c.z13);
        let dmdt = sls - ZNL * c.s3 * (c.z1 + c.z3 - 14.0 - 6.0 * emsq);
        let sghl = c.s4 * ZNL * (c.z31 + c.z33 - 6.0);
        let mut shll = -ZNL * c.s2 * (c.z21 + c.z23);
        if near_polar {
            shll = 0.0;
        }
        let mut domdt = sgs + sghl;
        let mut dnodt = shs;
        if sinim != 0.0 {
            domdt -= cosim / sinim * shll;
            dnodt += shll / sinim;
        }

        let gsto = gstime(inp.epoch_jd);
        let mut s = DeepSpace {
            p,
            irez,
            d2201: 0.0,
            d2211: 0.0,
            d3210: 0.0,
            d3222: 0.0,
            d4410: 0.0,
            d4422: 0.0,
            d5220: 0.0,
            d5232: 0.0,
            d5421: 0.0,
            d5433: 0.0,
            dedt,
            didt,
            dmdt,
            dnodt,
            domdt,
            del1: 0.0,
            del2: 0.0,
            del3: 0.0,
            xfact: 0.0,
            xlamo: 0.0,
            gsto,
            argpo: inp.argpo,
            argpdot: inp.argpdot,
            no: inp.no,
        };
        let theta = gsto % TAU;
        let aonv = (nm / inp.xke).powf(2.0 / 3.0);
        if irez == 2 {
            let cosisq = cosim * cosim;
            let em = ecco;
            let eoc = em * emsq;
            let g201 = -0.306 - (em - 0.64) * 0.440;
            let (g211, g310, g322, g410, g422, g520);
            if em <= 0.65 {
                g211 = 3.616 - 13.2470 * em + 16.2900 * emsq;
                g310 = -19.302 + 117.3900 * em - 228.4190 * emsq + 156.5910 * eoc;
                g322 = -18.9068 + 109.7927 * em - 214.6334 * emsq + 146.5816 * eoc;
                g410 = -41.122 + 242.6940 * em - 471.0940 * emsq + 313.9530 * eoc;
                g422 = -146.407 + 841.8800 * em - 1629.014 * emsq + 1083.4350 * eoc;
                g520 = -532.114 + 3017.977 * em - 5740.032 * emsq + 3708.2760 * eoc;
            } else {
                g211 = -72.099 + 331.819 * em - 508.738 * emsq + 266.724 * eoc;
                g310 = -346.844 + 1582.851 * em - 2415.925 * emsq + 1246.113 * eoc;
                g322 = -342.585 + 1554.908 * em - 2366.899 * emsq + 1215.972 * eoc;
                g410 = -1052.797 + 4758.686 * em - 7193.992 * emsq + 3651.957 * eoc;
                g422 = -3581.690 + 16178.110 * em - 24462.770 * emsq + 12422.520 * eoc;
                g520 = if em > 0.715 {
                    -5149.66 + 29936.92 * em - 54087.36 * emsq + 31324.56 * eoc
                } else {
                    1464.74 - 4664.75 * em + 3763.64 * emsq
                };
            }
            let (g533, g521, g532);
            if em < 0.7 {
                g533 = -919.22770 + 4988.6100 * em - 9064.7700 * emsq + 5542.21 * eoc;
                g521 = -822.71072 + 4568.6173 * em - 8491.4146 * emsq + 5337.524 * eoc;
                g532 = -853.66600 + 4690.2500 * em - 8624.7700 * emsq + 5341.4 * eoc;
            } else {
                g533 = -37995.780 + 161616.52 * em - 229838.20 * emsq + 109377.94 * eoc;
                g521 = -51752.104 + 218913.95 * em - 309468.16 * emsq + 146349.42 * eoc;
                g532 = -40023.880 + 170470.89 * em - 242699.48 * emsq + 115605.82 * eoc;
            }
            let sini2 = sinim * sinim;
            let f220 = 0.75 * (1.0 + 2.0 * cosim + cosisq);
            let f221 = 1.5 * sini2;
            let f321 = 1.875 * sinim * (1.0 - 2.0 * cosim - 3.0 * cosisq);
            let f322 = -1.875 * sinim * (1.0 + 2.0 * cosim - 3.0 * cosisq);
            let f441 = 35.0 * sini2 * f220;
            let f442 = 39.3750 * sini2 * sini2;
            let f522 = 9.84375
                * sinim
                * (sini2 * (1.0 - 2.0 * cosim - 5.0 * cosisq)
                    + 0.33333333 * (-2.0 + 4.0 * cosim + 6.0 * cosisq));
            let f523 = sinim
                * (4.92187512 * sini2 * (-2.0 - 4.0 * cosim + 10.0 * cosisq)
                    + 6.56250012 * (1.0 + 2.0 * cosim - 3.0 * cosisq));
            let f542 = 29.53125
                * sinim
                * (2.0 - 8.0 * cosim + cosisq * (-12.0 + 8.0 * cosim + 10.0 * cosisq));
            let f543 = 29.53125
                * sinim
                * (-2.0 - 8.0 * cosim + cosisq * (12.0 + 8.0 * cosim - 10.0 * cosisq));
            let xno2 = nm * nm;
            let ainv2 = aonv * aonv;
            let mut temp1 = 3.0 * xno2 * ainv2;
            let mut temp = temp1 * ROOT22;
            s.d2201 = temp * f220 * g201;
            s.d2211 = temp * f221 * g211;
            temp1 *= aonv;
            temp = temp1 * ROOT32;
            s.d3210 = temp * f321 * g310;
            s.d3222 = temp * f322 * g322;
            temp1 *= aonv;
            temp = 2.0 * temp1 * ROOT44;
            s.d4410 = temp * f441 * g410;
            s.d4422 = temp * f442 * g422;
            temp1 *= aonv;
            temp = temp1 * ROOT52;
            s.d5220 = temp * f522 * g520;
            s.d5232 = temp * f523 * g532;
            temp = 2.0 * temp1 * ROOT54;
            s.d5421 = temp * f542 * g521;
            s.d5433 = temp * f543 * g533;
            s.xlamo = (inp.mo + inp.nodeo + inp.nodeo - theta - theta) % TAU;
            s.xfact = inp.mdot + dmdt + 2.0 * (inp.nodedot + dnodt - RPTIM) - inp.no;
        } else if irez == 1 {
            let g200 = 1.0 + emsq * (-2.5 + 0.8125 * emsq);
            let g310 = 1.0 + 2.0 * emsq;
            let g300 = 1.0 + emsq * (-6.0 + 6.60937 * emsq);
            let f220 = 0.75 * (1.0 + cosim) * (1.0 + cosim);
            let f311 = 0.9375 * sinim * sinim * (1.0 + 3.0 * cosim) - 0.75 * (1.0 + cosim);
            let f330 = 1.0 + cosim;
            let f330 = 1.875 * f330 * f330 * f330;
            s.del1 = 3.0 * nm * nm * aonv * aonv;
            s.del2 = 2.0 * s.del1 * f220 * g200 * Q22;
            s.del3 = 3.0 * s.del1 * f330 * g300 * Q33 * aonv;
            s.del1 = s.del1 * f311 * g310 * Q31 * aonv;
            s.xlamo = (inp.mo + inp.nodeo + inp.argpo - theta) % TAU;
            s.xfact = inp.mdot + xpidot - RPTIM + dmdt + domdt + dnodt - inp.no;
        }
        s
    }

    /// `dspace`: the secular lunar-solar drift and the resonance, `t` minutes after the epoch.
    /// Returns `(mean motion, mean elements)` where the mean anomaly includes the resonance.
    pub(crate) fn secular(&self, t: f64, mut m: Mean) -> Result<(f64, Mean)> {
        m.e += self.dedt * t;
        m.inc += self.didt * t;
        m.argp += self.domdt * t;
        m.node += self.dnodt * t;
        m.m += self.dmdt * t;
        let mut nm = self.no;
        if self.irez == 0 {
            return Ok((nm, m));
        }
        let theta = (self.gsto + t * RPTIM) % TAU;
        let mut xni = self.no;
        let mut xli = self.xlamo;
        let mut atime = 0.0_f64;
        let delt = if t > 0.0 { STEP } else { -STEP };
        let ft;
        let (mut xndt, mut xnddt, mut xldot);
        let mut steps = 0usize;
        loop {
            if self.irez != 2 {
                xndt = self.del1 * (xli - FASX2).sin()
                    + self.del2 * (2.0 * (xli - FASX4)).sin()
                    + self.del3 * (3.0 * (xli - FASX6)).sin();
                xldot = xni + self.xfact;
                xnddt = self.del1 * (xli - FASX2).cos()
                    + 2.0 * self.del2 * (2.0 * (xli - FASX4)).cos()
                    + 3.0 * self.del3 * (3.0 * (xli - FASX6)).cos();
                xnddt *= xldot;
            } else {
                let xomi = self.argpo + self.argpdot * atime;
                let x2omi = xomi + xomi;
                let x2li = xli + xli;
                xndt = self.d2201 * (x2omi + xli - G22).sin()
                    + self.d2211 * (xli - G22).sin()
                    + self.d3210 * (xomi + xli - G32).sin()
                    + self.d3222 * (-xomi + xli - G32).sin()
                    + self.d4410 * (x2omi + x2li - G44).sin()
                    + self.d4422 * (x2li - G44).sin()
                    + self.d5220 * (xomi + xli - G52).sin()
                    + self.d5232 * (-xomi + xli - G52).sin()
                    + self.d5421 * (xomi + x2li - G54).sin()
                    + self.d5433 * (-xomi + x2li - G54).sin();
                xldot = xni + self.xfact;
                xnddt = self.d2201 * (x2omi + xli - G22).cos()
                    + self.d2211 * (xli - G22).cos()
                    + self.d3210 * (xomi + xli - G32).cos()
                    + self.d3222 * (-xomi + xli - G32).cos()
                    + self.d5220 * (xomi + xli - G52).cos()
                    + self.d5232 * (-xomi + xli - G52).cos()
                    + 2.0
                        * (self.d4410 * (x2omi + x2li - G44).cos()
                            + self.d4422 * (x2li - G44).cos()
                            + self.d5421 * (xomi + x2li - G54).cos()
                            + self.d5433 * (-xomi + x2li - G54).cos());
                xnddt *= xldot;
            }
            if (t - atime).abs() >= STEP {
                steps += 1;
                if steps > MAX_STEPS {
                    return Err(AeroError::NoSolution(
                        "the time since the epoch is too long for the resonance integration".into(),
                    ));
                }
                xli += xldot * delt + xndt * STEP2;
                xni += xndt * delt + xnddt * STEP2;
                atime += delt;
            } else {
                ft = t - atime;
                break;
            }
        }
        nm = xni + xndt * ft + xnddt * ft * ft * 0.5;
        let xl = xli + xldot * ft + xndt * ft * ft * 0.5;
        m.m = if self.irez != 1 {
            xl - 2.0 * m.node + 2.0 * theta
        } else {
            xl - m.node - m.argp + theta
        };
        let dndt = nm - self.no;
        nm = self.no + dndt;
        Ok((nm, m))
    }

    /// `dpper`: the lunar-solar periodic terms at `t` minutes, applied to the mean elements.
    pub(crate) fn periodics(&self, t: f64, mut m: Mean) -> Mean {
        let d = periodic_deltas(&self.p, t);
        // The reference model leaves the epoch values of the periodics in (they are not subtracted).
        let [pe, pinc, pl, mut pgh, mut ph] = d;
        m.inc += pinc;
        m.e += pe;
        let (sinip, cosip) = m.inc.sin_cos();
        if m.inc >= 0.2 {
            ph /= sinip;
            pgh -= cosip * ph;
            m.argp += pgh;
            m.node += ph;
            m.m += pl;
        } else {
            // Lyddane's modification for low inclinations.
            let (sinop, cosop) = m.node.sin_cos();
            let mut alfdp = sinip * sinop;
            let mut betdp = sinip * cosop;
            let dalf = ph * cosop + pinc * cosip * sinop;
            let dbet = -ph * sinop + pinc * cosip * cosop;
            alfdp += dalf;
            betdp += dbet;
            m.node %= TAU;
            let mut xls = m.m + m.argp + cosip * m.node;
            let dls = pl + pgh - pinc * m.node * sinip;
            xls += dls;
            let xnoh = m.node;
            m.node = alfdp.atan2(betdp);
            if (xnoh - m.node).abs() > PI {
                if m.node < xnoh {
                    m.node += TAU;
                } else {
                    m.node -= TAU;
                }
            }
            m.m += pl;
            m.argp = xls - m.m - cosip * m.node;
        }
        m
    }
}
