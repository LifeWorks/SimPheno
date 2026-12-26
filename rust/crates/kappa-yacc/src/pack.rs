//! Port of the table part of ocamlyacc's `output.c` (OCaml 4.14.2): the
//! `Parsing.parse_tables` arrays, with ocamlyacc's default gotos, vector
//! ordering, row sharing (`matching_vector`) and first-fit packing
//! (`pack_vector`) into `yytable`/`yycheck`.

use crate::lr::{Automaton, REDUCE, SHIFT};
use crate::reader::Grammar;

const MAXSHORT: i32 = i16::MAX as i32;
const MAXTABLE: i32 = 32500;

/// The arrays ocamlyacc writes into the generated `.ml` (as the values it
/// writes: `output_short` keeps 16 bits, read back as signed shorts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tables {
    pub yylhs: Vec<i16>,
    pub yylen: Vec<i16>,
    pub yydefred: Vec<i16>,
    pub yydgoto: Vec<i16>,
    pub yysindex: Vec<i16>,
    pub yyrindex: Vec<i16>,
    pub yygindex: Vec<i16>,
    pub yytable: Vec<i16>,
    pub yycheck: Vec<i16>,
    pub yytransl_const: Vec<i16>,
    pub yytransl_block: Vec<i16>,
    pub yytablesize: i64,
}

fn short(n: i32) -> i16 {
    (n & 0xffff) as u16 as i16
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackError(pub String);

struct Packer {
    nvectors: usize,
    froms: Vec<Option<Vec<i32>>>,
    tos: Vec<Option<Vec<i32>>>,
    tally: Vec<i32>,
    width: Vec<i32>,
    order: Vec<usize>,
    base: Vec<i32>,
    pos: Vec<i32>,
    maxtable: usize,
    table: Vec<i32>,
    check: Vec<i32>,
    lowzero: usize,
    high: usize,
}

impl Packer {
    fn sort_actions(&mut self) {
        self.order.clear();
        for i in 0..self.nvectors {
            if self.tally[i] > 0 {
                let t = self.tally[i];
                let w = self.width[i];
                let mut j = self.order.len() as i64 - 1;
                while j >= 0 && self.width[self.order[j as usize]] < w {
                    j -= 1;
                }
                while j >= 0
                    && self.width[self.order[j as usize]] == w
                    && self.tally[self.order[j as usize]] < t
                {
                    j -= 1;
                }
                self.order.insert((j + 1) as usize, i);
            }
        }
    }

    fn matching_vector(&self, vector: usize, nstates: usize) -> Option<usize> {
        let i = self.order[vector];
        if i >= 2 * nstates {
            return None;
        }
        let t = self.tally[i];
        let w = self.width[i];
        for prev in (0..vector).rev() {
            let j = self.order[prev];
            if self.width[j] != w || self.tally[j] != t {
                return None;
            }
            if self.tos[j] == self.tos[i] && self.froms[j] == self.froms[i] {
                return Some(j);
            }
        }
        None
    }

    fn pack_vector(&mut self, vector: usize) -> Result<i32, PackError> {
        let i = self.order[vector];
        let from = self.froms[i].clone().unwrap_or_default();
        let to = self.tos[i].clone().unwrap_or_default();
        let lowzero = self.lowzero as i32;
        let mut j = lowzero - from[0];
        for &f in &from[1..] {
            if lowzero - f > j {
                j = lowzero - f;
            }
        }
        loop {
            if j == 0 {
                j += 1;
                continue;
            }
            let mut ok = true;
            for &f in &from {
                if !ok {
                    break;
                }
                let loc = j + f;
                if loc as usize >= self.maxtable {
                    if loc >= MAXTABLE {
                        return Err(PackError("maximum table size exceeded".into()));
                    }
                    let mut newmax = self.maxtable;
                    loop {
                        newmax += 200;
                        if newmax > loc as usize {
                            break;
                        }
                    }
                    self.table.resize(newmax, 0);
                    self.check.resize(newmax, -1);
                    self.maxtable = newmax;
                }
                if self.check[loc as usize] != -1 {
                    ok = false;
                }
            }
            if ok && self.pos[..vector].contains(&j) {
                ok = false;
            }
            if ok {
                for (&f, &t) in from.iter().zip(to.iter()) {
                    let loc = (j + f) as usize;
                    self.table[loc] = t;
                    self.check[loc] = f;
                    if loc > self.high {
                        self.high = loc;
                    }
                }
                while self.lowzero < self.maxtable && self.check[self.lowzero] != -1 {
                    self.lowzero += 1;
                }
                return Ok(j);
            }
            j += 1;
        }
    }
}

/// `output_transl`, `output_rule_data`, `output_yydefred`,
/// `output_actions`.
pub fn tables(g: &Grammar, a: &Automaton) -> Result<Tables, PackError> {
    let nstates = a.nstates;
    let sv = &g.symbol_value;
    let mut transl_const = Vec::new();
    let mut transl_block = Vec::new();
    for i in 0..g.ntokens {
        if g.symbol_true_token[i] {
            if g.symbol_tag[i].is_none() {
                transl_const.push(short(sv[i]));
            } else {
                transl_block.push(short(sv[i]));
            }
        }
    }
    transl_const.push(0);
    transl_block.push(0);

    let mut yylhs = vec![short(sv[g.start_symbol])];
    for i in 3..g.nrules {
        yylhs.push(short(sv[g.rlhs[i] as usize]));
    }
    let mut yylen = vec![2];
    for i in 3..g.nrules {
        yylen.push(short(g.rrhs[i + 1] - g.rrhs[i] - 1));
    }
    let yydefred: Vec<i16> =
        a.defred.iter().map(|&d| if d > 0 { short(d as i32 - 2) } else { 0 }).collect();

    // output_actions
    let nvectors = 2 * nstates + g.nvars;
    let mut p = Packer {
        nvectors,
        froms: vec![None; nvectors],
        tos: vec![None; nvectors],
        tally: vec![0; nvectors],
        width: vec![0; nvectors],
        order: Vec::new(),
        base: vec![0; nvectors],
        pos: Vec::new(),
        maxtable: 1000,
        table: vec![0; 1000],
        check: vec![-1; 1000],
        lowzero: 0,
        high: 0,
    };
    // token_actions
    let nt = g.ntokens;
    for i in 0..nstates {
        if a.parser[i].is_empty() {
            continue;
        }
        let mut actionrow = vec![0i32; 2 * nt];
        let mut shiftcount = 0;
        let mut reducecount = 0;
        for act in &a.parser[i] {
            if act.suppressed == 0 {
                if act.action_code == SHIFT {
                    shiftcount += 1;
                    actionrow[act.symbol] = act.number as i32;
                } else if act.action_code == REDUCE && act.number != a.defred[i] {
                    reducecount += 1;
                    actionrow[act.symbol + nt] = act.number as i32;
                }
            }
        }
        p.tally[i] = shiftcount;
        p.tally[nstates + i] = reducecount;
        for (vec, off, count, adj) in [(i, 0, shiftcount, 0), (nstates + i, nt, reducecount, 2)] {
            if count > 0 {
                let mut r = Vec::new();
                let mut s = Vec::new();
                let mut min = MAXSHORT;
                let mut max = 0;
                for j in 0..nt {
                    if actionrow[off + j] != 0 {
                        min = min.min(sv[j]);
                        max = max.max(sv[j]);
                        r.push(sv[j]);
                        s.push(actionrow[off + j] - adj);
                    }
                }
                p.froms[vec] = Some(r);
                p.tos[vec] = Some(s);
                p.width[vec] = max - min + 1;
            }
        }
    }
    // goto_actions
    let mut yydgoto = Vec::new();
    for symbol in g.start_symbol + 1..g.nsyms {
        let (m, n) = (a.goto_map[symbol], a.goto_map[symbol + 1]);
        let default_state = if m == n {
            0
        } else {
            let mut count = vec![0usize; nstates];
            for i in m..n {
                count[a.to_state[i]] += 1;
            }
            let mut max = 0;
            let mut d = 0;
            for (i, &c) in count.iter().enumerate() {
                if c > max {
                    max = c;
                    d = i;
                }
            }
            d
        };
        yydgoto.push(short(default_state as i32));
        // save_column
        let mut f = Vec::new();
        let mut t = Vec::new();
        for i in m..n {
            if a.to_state[i] != default_state {
                f.push(a.from_state[i] as i32);
                t.push(a.to_state[i] as i32);
            }
        }
        if f.is_empty() {
            continue;
        }
        let symno = sv[symbol] as usize + 2 * nstates;
        p.tally[symno] = f.len() as i32;
        p.width[symno] = f[f.len() - 1] - f[0] + 1;
        p.froms[symno] = Some(f);
        p.tos[symno] = Some(t);
    }
    p.sort_actions();
    // pack_table
    let nentries = p.order.len();
    p.pos = vec![0; nentries];
    for i in 0..nentries {
        let place = match p.matching_vector(i, nstates) {
            Some(state) => p.base[state],
            None => p.pack_vector(i)?,
        };
        p.pos[i] = place;
        let o = p.order[i];
        p.base[o] = place;
    }
    let base: Vec<i16> = p.base.iter().map(|&b| short(b)).collect();
    Ok(Tables {
        yylhs,
        yylen,
        yydefred,
        yydgoto,
        yysindex: base[..nstates].to_vec(),
        yyrindex: base[nstates..2 * nstates].to_vec(),
        yygindex: base[2 * nstates..nvectors - 1].to_vec(),
        yytable: p.table[..=p.high].iter().map(|&x| short(x)).collect(),
        yycheck: p.check[..=p.high].iter().map(|&x| short(x)).collect(),
        yytransl_const: transl_const,
        yytransl_block: transl_block,
        yytablesize: p.high as i64,
    })
}
