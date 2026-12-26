//! Port of ocamlyacc's `lr0.c`, `closure.c`, `warshall.c`, `lalr.c` and
//! `mkpar.c` (OCaml 4.14.2): the LR(0) automaton in ocamlyacc's state
//! numbering, DeRemer–Pennello LALR(1) lookaheads, the parse actions with
//! precedence/associativity conflict resolution, and the default
//! reductions.

// a step-by-step port of C loops over parallel arrays
#![allow(clippy::needless_range_loop)]

use crate::reader::{Grammar, LEFT, RIGHT};

const BITS: usize = 32;

fn words(n: usize) -> usize {
    n.div_ceil(BITS)
}
fn bit(r: &[u32], n: usize) -> bool {
    (r[n / BITS] >> (n % BITS)) & 1 != 0
}
fn setbit(r: &mut [u32], n: usize) {
    r[n / BITS] |= 1 << (n % BITS);
}

pub const SHIFT: u8 = 1;
pub const REDUCE: u8 = 2;

#[derive(Clone, Debug)]
pub struct Action {
    pub symbol: usize,
    pub number: usize,
    pub prec: i32,
    pub action_code: u8,
    pub assoc: u8,
    /// 0: kept; 1: lost a conflict ocamlyacc reports; 2: resolved by
    /// precedence.
    pub suppressed: u8,
}

/// The automaton and the parse actions, as `make_parser` leaves them.
#[derive(Clone, Debug)]
pub struct Automaton {
    pub nstates: usize,
    pub accessing_symbol: Vec<usize>,
    /// Successor states of each state, ordered by accessing symbol.
    pub shifts: Vec<Vec<usize>>,
    pub reductions: Vec<Vec<usize>>,
    pub goto_map: Vec<usize>,
    pub from_state: Vec<usize>,
    pub to_state: Vec<usize>,
    pub parser: Vec<Vec<Action>>,
    pub defred: Vec<usize>,
    pub final_state: usize,
    pub sr_total: usize,
    pub rr_total: usize,
}

struct Lr0<'a> {
    g: &'a Grammar,
    derives: Vec<Vec<usize>>,
    nullable: Vec<bool>,
    first_derives: Vec<Vec<u32>>,
    itemset: Vec<usize>,
    kernel: Vec<Vec<usize>>,
    kernel_used: Vec<bool>,
    shift_symbol: Vec<usize>,
    /// `state_set`: first state whose kernel starts with an item.
    state_set: Vec<Option<usize>>,
    link: Vec<Option<usize>>,
    items: Vec<Vec<usize>>,
    accessing_symbol: Vec<usize>,
    shifts: Vec<Vec<usize>>,
    reductions: Vec<Vec<usize>>,
}

fn is_var(g: &Grammar, s: i32) -> bool {
    s >= g.start_symbol as i32
}

fn set_derives(g: &Grammar) -> Vec<Vec<usize>> {
    let mut d = vec![Vec::new(); g.nsyms];
    for (lhs, dl) in d.iter_mut().enumerate().skip(g.start_symbol) {
        for i in 0..g.nrules {
            if g.rlhs[i] == lhs as i32 {
                dl.push(i);
            }
        }
    }
    d
}

fn set_nullable(g: &Grammar) -> Vec<bool> {
    let mut nullable = vec![false; g.nsyms];
    let mut done = false;
    while !done {
        done = true;
        let mut i = 1;
        while i < g.nitems {
            let mut empty = true;
            let mut j;
            loop {
                j = g.ritem[i];
                if j < 0 {
                    break;
                }
                if !nullable[j as usize] {
                    empty = false;
                }
                i += 1;
            }
            if empty {
                let l = g.rlhs[(-j) as usize] as usize;
                if !nullable[l] {
                    nullable[l] = true;
                    done = false;
                }
            }
            i += 1;
        }
    }
    nullable
}

fn transitive_closure(r: &mut [Vec<u32>], n: usize) {
    for i in 0..n {
        let rowi = r[i].clone();
        for rowj in r.iter_mut().take(n) {
            if bit(rowj, i) {
                for (a, b) in rowj.iter_mut().zip(rowi.iter()) {
                    *a |= *b;
                }
            }
        }
    }
}

fn set_first_derives(g: &Grammar, derives: &[Vec<usize>]) -> Vec<Vec<u32>> {
    let nvars = g.nvars;
    let mut eff = vec![vec![0u32; words(nvars)]; nvars];
    for i in g.start_symbol..g.nsyms {
        for &rule in &derives[i] {
            if rule == 0 {
                break;
            }
            let symbol = g.ritem[g.rrhs[rule] as usize];
            if is_var(g, symbol) {
                setbit(&mut eff[i - g.start_symbol], symbol as usize - g.start_symbol);
            }
        }
    }
    transitive_closure(&mut eff, nvars);
    for (i, row) in eff.iter_mut().enumerate() {
        setbit(row, i);
    }
    let mut fd = vec![vec![0u32; words(g.nrules)]; g.nsyms];
    for i in g.start_symbol..g.nsyms {
        for j in g.start_symbol..g.nsyms {
            if bit(&eff[i - g.start_symbol], j - g.start_symbol) {
                for &rule in &derives[j] {
                    setbit(&mut fd[i], rule);
                }
            }
        }
    }
    fd
}

impl<'a> Lr0<'a> {
    fn closure(&mut self, nucleus: &[usize]) {
        let g = self.g;
        let mut ruleset = vec![0u32; words(g.nrules)];
        for &it in nucleus {
            let symbol = g.ritem[it];
            if is_var(g, symbol) {
                for (a, b) in ruleset.iter_mut().zip(self.first_derives[symbol as usize].iter()) {
                    *a |= *b;
                }
            }
        }
        self.itemset.clear();
        let mut csp = 0;
        for ruleno in 0..ruleset.len() * BITS {
            if bit(&ruleset, ruleno) {
                let itemno = g.rrhs[ruleno] as usize;
                while csp < nucleus.len() && nucleus[csp] < itemno {
                    self.itemset.push(nucleus[csp]);
                    csp += 1;
                }
                self.itemset.push(itemno);
                while csp < nucleus.len() && nucleus[csp] == itemno {
                    csp += 1;
                }
            }
        }
        self.itemset.extend_from_slice(&nucleus[csp..]);
    }

    fn new_state(&mut self, symbol: usize) -> usize {
        let n = self.items.len();
        self.items.push(self.kernel[symbol].clone());
        self.accessing_symbol.push(symbol);
        self.link.push(None);
        self.shifts.push(Vec::new());
        self.reductions.push(Vec::new());
        n
    }

    fn get_state(&mut self, symbol: usize) -> usize {
        let key = self.kernel[symbol][0];
        let mut sp = match self.state_set[key] {
            Some(s) => s,
            None => {
                let s = self.new_state(symbol);
                self.state_set[key] = Some(s);
                return s;
            }
        };
        loop {
            if self.items[sp] == self.kernel[symbol] {
                return sp;
            }
            match self.link[sp] {
                Some(l) => sp = l,
                None => {
                    let s = self.new_state(symbol);
                    self.link[sp] = Some(s);
                    return s;
                }
            }
        }
    }

    fn generate_states(&mut self) {
        let g = self.g;
        let start: Vec<usize> =
            self.derives[g.start_symbol].iter().map(|&r| g.rrhs[r] as usize).collect();
        self.items.push(start);
        self.accessing_symbol.push(0);
        self.link.push(None);
        self.shifts.push(Vec::new());
        self.reductions.push(Vec::new());
        let mut this = 0;
        while this < self.items.len() {
            let nucleus = self.items[this].clone();
            self.closure(&nucleus);
            // save_reductions
            let reds: Vec<usize> = self
                .itemset
                .iter()
                .filter(|&&i| g.ritem[i] < 0)
                .map(|&i| (-g.ritem[i]) as usize)
                .collect();
            self.reductions[this] = reds;
            // new_itemsets
            for k in self.kernel_used.iter_mut() {
                *k = false;
            }
            self.shift_symbol.clear();
            let itemset = self.itemset.clone();
            for i in itemset {
                let symbol = g.ritem[i];
                if symbol > 0 {
                    let s = symbol as usize;
                    if !self.kernel_used[s] {
                        self.kernel_used[s] = true;
                        self.shift_symbol.push(s);
                        self.kernel[s].clear();
                    }
                    self.kernel[s].push(i + 1);
                }
            }
            // append_states (insertion sort, as in C)
            let ss = &mut self.shift_symbol;
            for i in 1..ss.len() {
                let symbol = ss[i];
                let mut j = i;
                while j > 0 && ss[j - 1] > symbol {
                    ss[j] = ss[j - 1];
                    j -= 1;
                }
                ss[j] = symbol;
            }
            let syms = self.shift_symbol.clone();
            let mut shiftset = Vec::with_capacity(syms.len());
            for s in syms {
                shiftset.push(self.get_state(s));
            }
            self.shifts[this] = shiftset;
            this += 1;
        }
    }
}

struct Lalr {
    tokensetsize: usize,
    lookaheads: Vec<usize>,
    la_ruleno: Vec<usize>,
    la: Vec<u32>,
    lookback: Vec<Vec<usize>>,
    goto_map: Vec<usize>,
    from_state: Vec<usize>,
    to_state: Vec<usize>,
    f: Vec<u32>,
    index: Vec<usize>,
    vertices: Vec<usize>,
    top: usize,
    infinity: usize,
}

impl Lalr {
    fn map_goto(&self, state: usize, symbol: usize) -> usize {
        let mut low = self.goto_map[symbol] as i64;
        let mut high = self.goto_map[symbol + 1] as i64;
        loop {
            debug_assert!(low <= high);
            let middle = ((low + high) >> 1) as usize;
            let s = self.from_state[middle];
            if s == state {
                return middle;
            } else if s < state {
                low = middle as i64 + 1;
            } else {
                high = middle as i64 - 1;
            }
        }
    }

    fn digraph(&mut self, relation: &[Option<Vec<usize>>]) {
        let ngotos = self.from_state.len();
        self.infinity = ngotos + 2;
        self.index = vec![0; ngotos + 1];
        self.vertices = vec![0; ngotos + 1];
        self.top = 0;
        for i in 0..ngotos {
            if self.index[i] == 0 && relation[i].is_some() {
                self.traverse(i, relation);
            }
        }
    }

    fn traverse(&mut self, i: usize, r: &[Option<Vec<usize>>]) {
        let ts = self.tokensetsize;
        self.top += 1;
        self.vertices[self.top] = i;
        let height = self.top;
        self.index[i] = height;
        if let Some(rp) = &r[i] {
            for &j in rp {
                if self.index[j] == 0 {
                    self.traverse(j, r);
                }
                if self.index[i] > self.index[j] {
                    self.index[i] = self.index[j];
                }
                for k in 0..ts {
                    let v = self.f[j * ts + k];
                    self.f[i * ts + k] |= v;
                }
            }
        }
        if self.index[i] == height {
            loop {
                let j = self.vertices[self.top];
                self.top -= 1;
                self.index[j] = self.infinity;
                if i == j {
                    break;
                }
                for k in 0..ts {
                    self.f[j * ts + k] = self.f[i * ts + k];
                }
            }
        }
    }
}

fn transpose(r: &[Option<Vec<usize>>], n: usize) -> Vec<Option<Vec<usize>>> {
    let mut new_r: Vec<Option<Vec<usize>>> = vec![None; n];
    for (i, row) in r.iter().enumerate() {
        if let Some(row) = row {
            for &j in row {
                new_r[j].get_or_insert_with(Vec::new).push(i);
            }
        }
    }
    new_r
}

/// `lr0(); lalr(); make_parser();`
pub fn build(g: &Grammar) -> Automaton {
    let derives = set_derives(g);
    let nullable = set_nullable(g);
    let first_derives = set_first_derives(g, &derives);
    let mut lr0 = Lr0 {
        g,
        derives,
        nullable,
        first_derives,
        itemset: Vec::new(),
        kernel: vec![Vec::new(); g.nsyms],
        kernel_used: vec![false; g.nsyms],
        shift_symbol: Vec::new(),
        state_set: vec![None; g.nitems],
        link: Vec::new(),
        items: Vec::new(),
        accessing_symbol: Vec::new(),
        shifts: Vec::new(),
        reductions: Vec::new(),
    };
    lr0.generate_states();
    let nstates = lr0.items.len();
    let accessing_symbol = lr0.accessing_symbol.clone();
    let shifts = lr0.shifts.clone();
    let reductions = lr0.reductions.clone();
    let derives = lr0.derives;
    let nullable = lr0.nullable;

    // lalr()
    let ts = words(g.ntokens);
    let mut lookaheads = vec![0usize; nstates + 1];
    let mut k = 0;
    for i in 0..nstates {
        lookaheads[i] = k;
        k += reductions[i].len();
    }
    lookaheads[nstates] = k;
    let la_ruleno: Vec<usize> = reductions.iter().flatten().copied().collect();
    // set_goto_map
    let mut goto_count = vec![0usize; g.nsyms + 1];
    let mut ngotos = 0;
    for sh in &shifts {
        for &s in sh.iter().rev() {
            let symbol = accessing_symbol[s];
            if symbol < g.start_symbol {
                break;
            }
            ngotos += 1;
            goto_count[symbol] += 1;
        }
    }
    let mut goto_map = vec![0usize; g.nsyms + 1];
    let mut temp_map = vec![0usize; g.nsyms + 1];
    let mut k = 0;
    for i in g.ntokens..g.nsyms {
        temp_map[i] = k;
        goto_map[i] = k;
        k += goto_count[i];
    }
    goto_map[g.nsyms] = ngotos;
    temp_map[g.nsyms] = ngotos;
    let mut from_state = vec![0usize; ngotos];
    let mut to_state = vec![0usize; ngotos];
    for (state1, sh) in shifts.iter().enumerate() {
        for &state2 in sh.iter().rev() {
            let symbol = accessing_symbol[state2];
            if symbol < g.start_symbol {
                break;
            }
            let k = temp_map[symbol];
            temp_map[symbol] += 1;
            from_state[k] = state1;
            to_state[k] = state2;
        }
    }
    let mut lalr = Lalr {
        tokensetsize: ts,
        lookaheads,
        la_ruleno,
        la: Vec::new(),
        lookback: Vec::new(),
        goto_map,
        from_state,
        to_state,
        f: vec![0u32; ngotos * ts],
        index: Vec::new(),
        vertices: Vec::new(),
        top: 0,
        infinity: 0,
    };
    let nla = lalr.lookaheads[nstates];
    lalr.la = vec![0u32; nla * ts];
    lalr.lookback = vec![Vec::new(); nla];
    // initialize_F
    let mut reads: Vec<Option<Vec<usize>>> = vec![None; ngotos];
    for i in 0..ngotos {
        let stateno = lalr.to_state[i];
        let sp = &shifts[stateno];
        let mut j = 0;
        while j < sp.len() {
            let symbol = accessing_symbol[sp[j]];
            if symbol >= g.start_symbol {
                break;
            }
            setbit(&mut lalr.f[i * ts..(i + 1) * ts], symbol);
            j += 1;
        }
        let mut edges = Vec::new();
        while j < sp.len() {
            let symbol = accessing_symbol[sp[j]];
            if nullable[symbol] {
                edges.push(lalr.map_goto(stateno, symbol));
            }
            j += 1;
        }
        if !edges.is_empty() {
            reads[i] = Some(edges);
        }
    }
    if ngotos > 0 {
        setbit(&mut lalr.f[0..ts], 0);
    }
    lalr.digraph(&reads);
    // build_relations
    let mut includes: Vec<Option<Vec<usize>>> = vec![None; ngotos];
    for i in 0..ngotos {
        let mut edges = Vec::new();
        let state1 = lalr.from_state[i];
        let symbol1 = accessing_symbol[lalr.to_state[i]];
        for &rule in &derives[symbol1] {
            let mut states = vec![state1];
            let mut stateno = state1;
            let mut rp = g.rrhs[rule] as usize;
            while g.ritem[rp] >= 0 {
                let symbol2 = g.ritem[rp] as usize;
                for &s in &shifts[stateno] {
                    stateno = s;
                    if accessing_symbol[s] == symbol2 {
                        break;
                    }
                }
                states.push(stateno);
                rp += 1;
            }
            // add_lookback_edge
            let (lo, hi) = (lalr.lookaheads[stateno], lalr.lookaheads[stateno + 1]);
            if let Some(pos) = (lo..hi).find(|&x| lalr.la_ruleno[x] == rule) {
                lalr.lookback[pos].insert(0, i);
            }
            let mut length = states.len() - 1;
            loop {
                if rp == 0 {
                    break;
                }
                rp -= 1;
                let sym = g.ritem[rp];
                if is_var(g, sym) {
                    length -= 1;
                    let st = states[length];
                    edges.push(lalr.map_goto(st, sym as usize));
                    if nullable[sym as usize] && length > 0 {
                        continue;
                    }
                }
                break;
            }
        }
        if !edges.is_empty() {
            includes[i] = Some(edges);
        }
    }
    let includes = transpose(&includes, ngotos);
    // compute_FOLLOWS
    lalr.digraph(&includes);
    // compute_lookaheads
    for i in 0..nla {
        for &gt in &lalr.lookback[i] {
            for w in 0..ts {
                let v = lalr.f[gt * ts + w];
                lalr.la[i * ts + w] |= v;
            }
        }
    }

    // make_parser()
    let mut parser: Vec<Vec<Action>> = Vec::with_capacity(nstates);
    for stateno in 0..nstates {
        let mut actions: Vec<Action> = Vec::new();
        for &k in &shifts[stateno] {
            let symbol = accessing_symbol[k];
            if symbol < g.start_symbol {
                actions.push(Action {
                    symbol,
                    number: k,
                    prec: g.symbol_prec[symbol],
                    action_code: SHIFT,
                    assoc: g.symbol_assoc[symbol],
                    suppressed: 0,
                });
            }
        }
        for i in lalr.lookaheads[stateno]..lalr.lookaheads[stateno + 1] {
            let ruleno = lalr.la_ruleno[i];
            for j in (0..g.ntokens).rev() {
                if bit(&lalr.la[i * ts..(i + 1) * ts], j) {
                    add_reduce(g, &mut actions, ruleno, j);
                }
            }
        }
        parser.push(actions);
    }
    // find_final_state
    let goal = g.ritem[1] as usize;
    let mut final_state = 0;
    for &s in shifts[0].iter().rev() {
        final_state = s;
        if accessing_symbol[s] == goal {
            break;
        }
    }
    // remove_conflicts
    let mut sr_total = 0;
    let mut rr_total = 0;
    for (i, acts) in parser.iter_mut().enumerate() {
        let mut symbol: i64 = -1;
        let mut pref = 0;
        for p in 0..acts.len() {
            if acts[p].symbol as i64 != symbol {
                pref = p;
                symbol = acts[p].symbol as i64;
            } else if i == final_state && symbol == 0 {
                sr_total += 1;
                acts[p].suppressed = 1;
            } else if acts[pref].action_code == SHIFT {
                if acts[pref].prec > 0 && acts[p].prec > 0 {
                    if acts[pref].prec < acts[p].prec {
                        acts[pref].suppressed = 2;
                        pref = p;
                    } else if acts[pref].prec > acts[p].prec {
                        acts[p].suppressed = 2;
                    } else if acts[pref].assoc == LEFT {
                        acts[pref].suppressed = 2;
                        pref = p;
                    } else if acts[pref].assoc == RIGHT {
                        acts[p].suppressed = 2;
                    } else {
                        acts[pref].suppressed = 2;
                        acts[p].suppressed = 2;
                    }
                } else {
                    sr_total += 1;
                    acts[p].suppressed = 1;
                }
            } else {
                rr_total += 1;
                acts[p].suppressed = 1;
            }
        }
    }
    // defreds
    let defred: Vec<usize> = parser.iter().map(|acts| sole_reduction(acts)).collect();

    Automaton {
        nstates,
        accessing_symbol,
        shifts,
        reductions,
        goto_map: lalr.goto_map,
        from_state: lalr.from_state,
        to_state: lalr.to_state,
        parser,
        defred,
        final_state,
        sr_total,
        rr_total,
    }
}

fn add_reduce(g: &Grammar, actions: &mut Vec<Action>, ruleno: usize, symbol: usize) {
    let mut next = 0;
    while next < actions.len() && actions[next].symbol < symbol {
        next += 1;
    }
    while next < actions.len()
        && actions[next].symbol == symbol
        && actions[next].action_code == SHIFT
    {
        next += 1;
    }
    while next < actions.len()
        && actions[next].symbol == symbol
        && actions[next].action_code == REDUCE
        && actions[next].number < ruleno
    {
        next += 1;
    }
    actions.insert(
        next,
        Action {
            symbol,
            number: ruleno,
            prec: g.rprec[ruleno],
            action_code: REDUCE,
            assoc: g.rassoc[ruleno],
            suppressed: 0,
        },
    );
}

fn sole_reduction(acts: &[Action]) -> usize {
    let mut count = 0;
    let mut ruleno = 0;
    for p in acts {
        if p.action_code == SHIFT && p.suppressed == 0 {
            return 0;
        } else if p.action_code == REDUCE && p.suppressed == 0 {
            if ruleno > 0 && p.number != ruleno {
                return 0;
            }
            if p.symbol != 1 {
                count += 1;
            }
            ruleno = p.number;
        }
    }
    if count == 0 {
        0
    } else {
        ruleno
    }
}
