(** Debug-only, event-level tracing used to compare simulator implementations
    (OCaml oracle vs Rust port) event by event.

    Enabled iff the environment variable [KAPPA_LOCKSTEP] names a file. When
    disabled every function is a cheap no-op and the simulation is unchanged.

    Each simulation loop iteration emits one JSON line; see
    docs/rust-rewrite/LOCKSTEP.md for the schema and the exact definition of
    every hash, so that other implementations can reproduce them. *)

val enabled : bool

val full_hash_due : unit -> bool
(** whether graph/activity hashes should be computed for this iteration
    ([KAPPA_LOCKSTEP_EVERY], default 1) *)

val next_iteration : unit -> unit

(** {2 FNV-1a 64-bit hashing (reproducible across languages)} *)

type hasher

val hasher : unit -> hasher
val feed_string : hasher -> string -> unit

val feed_int : hasher -> int -> unit
(** feeds the decimal representation followed by [';'] *)

val feed_float : hasher -> float -> unit
(** feeds the 16 lowercase hex digits of the IEEE-754 bits followed by [';'] *)

val hex : hasher -> string
(** 16 lowercase hex digits *)

val rng_fingerprint : Random.State.t -> string
(** hash of the full internal state of an OCaml 4.14 [Random.State.t]:
    feed_int idx, then feed_int of each of the 55 words *)

(** {2 Per-iteration record} *)

val begin_iteration :
  event:int -> time:float -> activity:float -> rd:float -> dt:float -> unit

val set_pick : rule:int -> unary:bool -> roots:int list option -> unit
(** [roots] are given in connected-component order (None: no instance) *)

val set_outcome : string -> unit

val end_iteration :
  event:int ->
  time:float ->
  null_events:int ->
  rng:string ->
  graph:string ->
  activities:string ->
  unit
