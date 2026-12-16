//! Port of core/cflow/tick_stories.ml: the progress bar of the story
//! engine.
//!
//! Integer arithmetic as in OCaml (truncating division); a division by
//! zero (only reachable with a negative counter and no stories) is OCaml's
//! `Division_by_zero`.

use kappa_grammar::configuration::Configuration;
use kappa_logging::exn::Exn;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::remanent_parameters_sig::ProgressBar;

/// `tick_stories f conf save_progress_bar (init, last, counter, n_stories)`
pub fn tick_stories(
    f: &Logger,
    conf: &Configuration,
    save_progress_bar: &dyn Fn(ProgressBar),
    (init, last, counter, n_stories): ProgressBar,
) -> Result<ProgressBar, Exn> {
    if !init {
        let mut c = conf.progress_size;
        loggers::print_newline(f);
        while c > 0 {
            lfprintf!(f, "_");
            c -= 1;
        }
        loggers::print_newline(f);
    }
    let n = if n_stories <= 0 && counter == 0 {
        conf.progress_size
    } else if counter > n_stories {
        0
    } else {
        if n_stories == 0 {
            return Err(Exn::DivisionByZero);
        }
        let nc = counter.wrapping_mul(conf.progress_size) / n_stories;
        let nl = last.wrapping_mul(conf.progress_size) / n_stories;
        nc - nl
    };
    let ch = [conf.progress_char];
    for _ in 0..n.max(0) {
        lfprintf!(f, "%s", &ch[..]);
    }
    loggers::flush_logger(f);
    if counter == n_stories {
        loggers::print_newline(f);
    }
    let bar = (true, counter, counter + 1, n_stories);
    save_progress_bar(bar);
    Ok(bar)
}
