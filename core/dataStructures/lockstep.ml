(* The file is opened in append mode and each run starts with a header line
   {"start":[args]} (argv without the program path), so that scripts invoking
   KaSim several times produce one comparable trace. *)
let channel =
  match Sys.getenv_opt "KAPPA_LOCKSTEP" with
  | None | Some "" -> None
  | Some path ->
    let oc =
      open_out_gen [ Open_wronly; Open_creat; Open_append; Open_text ] 0o644 path
    in
    let args =
      match Array.to_list Sys.argv with
      | [] -> []
      | _ :: t -> t
    in
    let () =
      Printf.fprintf oc "{\"start\":[%s]}\n"
        (String.concat "," (List.map (fun a -> Printf.sprintf "%S" a) args))
    in
    let () = flush oc in
    Some oc

let enabled = channel <> None

(* Full-state hashes (graph, activities) are O(size of the state). They are
   computed every [KAPPA_LOCKSTEP_EVERY] iterations (default 1 = always);
   other lines carry "-" for those fields. The rng fingerprint is always
   computed. *)
let every =
  match Sys.getenv_opt "KAPPA_LOCKSTEP_EVERY" with
  | None | Some "" -> 1
  | Some s ->
    (match int_of_string_opt s with
    | Some n when n >= 1 -> n
    | _ -> failwith "KAPPA_LOCKSTEP_EVERY must be a positive integer")

let iteration = ref 0
let full_hash_due () = enabled && !iteration mod every = 0
let next_iteration () = incr iteration

type hasher = { mutable h: Int64.t }

let fnv_offset = 0xcbf29ce484222325L
let fnv_prime = 0x100000001b3L
let hasher () = { h = fnv_offset }

let feed_string t s =
  String.iter
    (fun c ->
      t.h <- Int64.mul (Int64.logxor t.h (Int64.of_int (Char.code c))) fnv_prime)
    s

let feed_int t i =
  feed_string t (string_of_int i);
  feed_string t ";"

let feed_float t f =
  feed_string t (Printf.sprintf "%016Lx" (Int64.bits_of_float f));
  feed_string t ";"

let hex t = Printf.sprintf "%016Lx" t.h

(* OCaml 4.14: type t = { st : int array; mutable idx : int } *)
let rng_fingerprint (rs : Random.State.t) =
  let r = Obj.repr rs in
  let st : int array = Obj.obj (Obj.field r 0) in
  let idx : int = Obj.obj (Obj.field r 1) in
  let t = hasher () in
  feed_int t idx;
  Array.iter (feed_int t) st;
  hex t

type pending = {
  mutable ev0: int;
  mutable t0: float;
  mutable activity: float;
  mutable rd: float;
  mutable dt: float;
  mutable pick: (int * bool * int list option) option;
  mutable outcome: string;
}

let p =
  {
    ev0 = 0;
    t0 = 0.;
    activity = 0.;
    rd = 0.;
    dt = 0.;
    pick = None;
    outcome = "none";
  }

let begin_iteration ~event ~time ~activity ~rd ~dt =
  if enabled then (
    p.ev0 <- event;
    p.t0 <- time;
    p.activity <- activity;
    p.rd <- rd;
    p.dt <- dt;
    p.pick <- None;
    p.outcome <- "none"
  )

let set_pick ~rule ~unary ~roots =
  if enabled then p.pick <- Some (rule, unary, roots)

let set_outcome s = if enabled then p.outcome <- s

(* floats are printed exactly as their IEEE bits (hex) plus a %.17g for humans *)
let jfloat f = Printf.sprintf "[\"%016Lx\",\"%.17g\"]" (Int64.bits_of_float f) f

let end_iteration ~event ~time ~null_events ~rng ~graph ~activities =
  match channel with
  | None -> ()
  | Some oc ->
    let pick =
      match p.pick with
      | None -> "null"
      | Some (rule, unary, roots) ->
        Printf.sprintf "{\"rule\":%d,\"unary\":%b,\"roots\":%s}" rule unary
          (match roots with
          | None -> "null"
          | Some l -> "[" ^ String.concat "," (List.map string_of_int l) ^ "]")
    in
    Printf.fprintf oc
      "{\"ev0\":%d,\"t0\":%s,\"activity\":%s,\"rd\":%s,\"dt\":%s,\"pick\":%s,\"outcome\":\"%s\",\"ev\":%d,\"t\":%s,\"null_events\":%d,\"rng\":\"%s\",\"graph\":\"%s\",\"activities\":\"%s\"}\n"
      p.ev0 (jfloat p.t0) (jfloat p.activity) (jfloat p.rd) (jfloat p.dt) pick
      p.outcome event (jfloat time) null_events rng graph activities;
    flush oc
