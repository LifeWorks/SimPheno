(* Phase 7 oracle for the toolset crate (rust/crates/kappa-toolset):
   core/KaSa_rep/more_datastructures (library kappa_kasa_kastor_toolset).
   Protocol: one JSON request per line on stdin, one JSON answer per line
   (docs/rust-rewrite/ORACLE.md).

   Every command runs a sequence of ops on a parameters record (Server
   mode) whose logger writes into a buffer, with the stdout channel
   captured (Int_storage prints there), and answers
     {"results": [[R, N], ...],     one per op (N: number of uncaught
                                    errors after the op)
      "errors": Exception_without_parameter.to_json of the final error log,
      "log": the logger buffer, "out": what was written on stdout}
   (strings with bytes >= 0x80 or '\' escaped as \xHH).  When an op raises,
   the results stop there and the answer has "exn": Printexc.to_string.

   Commands:
   - {"cmd":"storage","kind":K,"ops":[...]}: Int_storage modules
     K = "int_storage" | "nearly_inf" | "quick_nearly_inf" |
     "quick_int_storage" | "int_int" | "nearly_inf_int_int" |
     "nearly_inf_int_int_int".  Values are ints, keys are ints, [i,j] or
     [i,[j,k]].  Every op that returns a storage pushes it as a new
     version that becomes the current one; ["goto", J] makes version J
     current again (aliasing of imperative arrays is observable).
     Ops: ["create",D] ["create_biggest_key",K] ["init",D] ["set",K,V]
     ["free",K] ["get",K] ["unsafe_get",K] ["dimension"] ["key_list"]
     ["iter"] ["fold"] ["for_all",V] (stops at value V) ["fwi",N]
     (fold_with_interruption raising Sys.Break at the N-th call)
     ["fold2",J] ["fold2_common",J] (with version J) ["print"]
     ["free_all"] ["expand_and_copy",D] ["goto",J].  An op that raises
    answers ["exn", Printexc.to_string, [the callback calls before]]
    (the session goes on).
   - {"cmd":"setmap", "ops":[...]}: Map_wrapper.Make (Mods.IntSetMap):
     sets/maps of ints in numbered registers, see [handle_setmap].
   - other commands: see [handle]. *)

let esc_bytes s =
  let b = Buffer.create (String.length s) in
  String.iter
    (fun c ->
      if Char.code c >= 0x80 || c = '\\' then
        Buffer.add_string b (Printf.sprintf "\\x%02X" (Char.code c))
      else
        Buffer.add_char b c)
    s;
  Buffer.contents b

let to_int = Yojson.Basic.Util.to_int
let to_list = Yojson.Basic.Util.to_list
let to_str = Yojson.Basic.Util.to_string
let field = Yojson.Basic.Util.member
let ints l = `List (List.map (fun i -> `Int i) l)

let capture f =
  let () = Format.pp_print_flush Format.std_formatter () in
  let () = Format.pp_print_flush Format.err_formatter () in
  let () = flush stdout and () = flush stderr in
  let tmp_out = Filename.temp_file "oracle_toolset" ".out" in
  let fd_out = Unix.openfile tmp_out [ Unix.O_WRONLY; Unix.O_TRUNC ] 0o600 in
  let save_out = Unix.dup Unix.stdout in
  let () = Unix.dup2 fd_out Unix.stdout in
  let restore () =
    let () = Format.pp_print_flush Format.std_formatter () in
    let () = flush stdout in
    let () = Unix.dup2 save_out Unix.stdout in
    List.iter Unix.close [ fd_out; save_out ]
  in
  let read f =
    let ic = open_in_bin f in
    let s = really_input_string ic (in_channel_length ic) in
    close_in ic;
    Sys.remove f;
    s
  in
  let r = try Ok (f ()) with e -> Error e in
  let () = restore () in
  let o = read tmp_out in
  r, o

let buffer_parameters () =
  let p =
    Remanent_parameters.get_parameters
      ~called_from:Remanent_parameters_sig.Server ()
  in
  let b = Buffer.create 16 in
  let f = Format.formatter_of_buffer b in
  let p =
    { p with Remanent_parameters_sig.logger = Loggers.open_logger_from_formatter f }
  in
  p, b, f

(* run [body p error results] where [results] collects one json per op *)
let run_session body =
  let p, b, f = buffer_parameters () in
  let results = ref [] in
  let error = ref Exception.empty_exceptions_caught_and_uncaught in
  let r, out = capture (fun () -> body p error results) in
  let () = Format.pp_print_flush f () in
  let base =
    [
      "results", `List (List.rev !results);
      "errors", Exception_without_parameter.to_json !error;
      "log", `String (esc_bytes (Buffer.contents b));
      "out", `String (esc_bytes out);
    ]
  in
  match r with
  | Ok () -> `Assoc base
  | Error e -> `Assoc (("exn", `String (Printexc.to_string e)) :: base)

(* ---------------------------------------------------------------- *)
(* Int_storage *)

module type KEYED = sig
  include Int_storage.Storage

  val key_of_json : Yojson.Basic.t -> key
  val key_to_json : key -> Yojson.Basic.t
  val dim_of_json : Yojson.Basic.t -> dimension
  val dim_to_json : dimension -> Yojson.Basic.t
end

module Int_keys = struct
  let key_of_json = to_int
  let key_to_json i = `Int i
  let dim_of_json = to_int
  let dim_to_json i = `Int i
end

module K_int_storage = struct
  include Int_storage.Int_storage_imperatif
  include Int_keys
end

module K_nearly_inf = struct
  include Int_storage.Nearly_inf_Imperatif
  include Int_keys
end

module K_quick_nearly_inf = struct
  include Int_storage.Quick_Nearly_inf_Imperatif
  include Int_keys
end

module Quick_int = Int_storage.Quick_key_list (Int_storage.Int_storage_imperatif)

module K_quick_int_storage = struct
  include Quick_int
  include Int_keys
end

let pair_of_json f g = function
  | `List [ a; b ] -> f a, g b
  | _ -> failwith "pair expected"

let pair_to_json f g (a, b) = `List [ f a; g b ]

module K_int_int = struct
  include Int_storage.Int_Int_storage_Imperatif_Imperatif

  let key_of_json = pair_of_json to_int to_int
  let key_to_json = pair_to_json (fun i -> `Int i) (fun i -> `Int i)
  let dim_of_json = key_of_json
  let dim_to_json = key_to_json
end

module K_nearly_inf_int_int = struct
  include Int_storage.Nearly_Inf_Int_Int_storage_Imperatif_Imperatif

  let key_of_json = pair_of_json to_int to_int
  let key_to_json = pair_to_json (fun i -> `Int i) (fun i -> `Int i)
  let dim_of_json = key_of_json
  let dim_to_json = key_to_json
end

module K_nearly_inf_int_int_int = struct
  include Int_storage.Nearly_Inf_Int_Int_Int_storage_Imperatif_Imperatif_Imperatif

  let key_of_json = pair_of_json to_int (pair_of_json to_int to_int)

  let key_to_json =
    pair_to_json (fun i -> `Int i) (pair_to_json (fun i -> `Int i) (fun i -> `Int i))

  let dim_of_json = key_of_json
  let dim_to_json = key_to_json
end

module Run_storage (S : KEYED) = struct
  let run ops p error results =
    let versions = ref [||] in
    let cur = ref None in
    let push t =
      versions := Array.append !versions [| t |];
      cur := Some t
    in
    let get_cur () =
      match !cur with
      | Some t -> t
      | None -> failwith "no current storage"
    in
    let res r =
      let n =
        List.length (Exception_without_parameter.get_uncaught_exception_list !error)
      in
      results := `List [ r; `Int n ] :: !results
    in
    let counter = ref 0 in
    let partial = ref [] in
    let kv k v =
      let x = `List [ S.key_to_json k; `Int v ] in
      partial := x :: !partial;
      x
    in
    let tr x =
      partial := x :: !partial;
      x
    in
    List.iter
      (fun op ->
        partial := [];
        try
        match to_list op with
        | [ `String "create"; d ] ->
          let e, t = S.create p !error (S.dim_of_json d) in
          error := e;
          push t;
          res `Null
        | [ `String "create_biggest_key"; k ] ->
          let e, t = S.create_biggest_key p !error (S.key_of_json k) in
          error := e;
          push t;
          res `Null
        | [ `String "init"; d ] ->
          let calls = ref [] in
          let e, t =
            S.init p !error (S.dim_of_json d) (fun _ e k ->
                let v = !counter in
                incr counter;
                calls := tr (S.key_to_json k) :: !calls;
                e, v)
          in
          error := e;
          push t;
          res (`List (List.rev !calls))
        | [ `String "set"; k; v ] ->
          let e, t = S.set p !error (S.key_of_json k) (to_int v) (get_cur ()) in
          error := e;
          push t;
          res `Null
        | [ `String "free"; k ] ->
          let e, t = S.free p !error (S.key_of_json k) (get_cur ()) in
          error := e;
          push t;
          res `Null
        | [ `String "get"; k ] ->
          let e, v = S.get p !error (S.key_of_json k) (get_cur ()) in
          error := e;
          res
            (match v with
            | None -> `Null
            | Some v -> `Int v)
        | [ `String "unsafe_get"; k ] ->
          let e, v = S.unsafe_get p !error (S.key_of_json k) (get_cur ()) in
          error := e;
          res
            (match v with
            | None -> `Null
            | Some v -> `Int v)
        | [ `String "dimension" ] ->
          let e, d = S.dimension p !error (get_cur ()) in
          error := e;
          res (S.dim_to_json d)
        | [ `String "key_list" ] ->
          let e, l = S.key_list p !error (get_cur ()) in
          error := e;
          res (`List (List.map S.key_to_json l))
        | [ `String "iter" ] ->
          let l = ref [] in
          let e =
            S.iter p !error
              (fun _ e k v ->
                l := kv k v :: !l;
                e)
              (get_cur ())
          in
          error := e;
          res (`List (List.rev !l))
        | [ `String "fold" ] ->
          let e, l =
            S.fold p !error (fun _ e k v l -> e, kv k v :: l) (get_cur ()) []
          in
          error := e;
          res (`List (List.rev l))
        | [ `String "for_all"; stop ] ->
          let stop = to_int stop in
          let l = ref [] in
          let e, b =
            S.for_all p !error
              (fun _ e k v ->
                l := kv k v :: !l;
                e, v <> stop)
              (get_cur ())
          in
          error := e;
          res (`List [ `Bool b; `List (List.rev !l) ])
        | [ `String "fwi"; n ] ->
          let n = to_int n in
          let calls = ref 0 in
          let e, l =
            S.fold_with_interruption p !error
              (fun _ e k v l ->
                let c = !calls in
                incr calls;
                if c = n then raise Sys.Break else e, kv k v :: l)
              (get_cur ()) []
          in
          error := e;
          res (`List [ `Int !calls; `List (List.rev l) ])
        | [ `String "fold2"; j ] ->
          let other = !versions.(to_int j) in
          let e, l =
            S.fold2 p !error
              (fun _ e k v l -> e, tr (`List [ `String "f"; S.key_to_json k; `Int v ]) :: l)
              (fun _ e k v l -> e, tr (`List [ `String "g"; S.key_to_json k; `Int v ]) :: l)
              (fun _ e k v w l ->
                e, tr (`List [ `String "h"; S.key_to_json k; `Int v; `Int w ]) :: l)
              (get_cur ()) other []
          in
          error := e;
          res (`List (List.rev l))
        | [ `String "fold2_common"; j ] ->
          let other = !versions.(to_int j) in
          let e, l =
            S.fold2_common p !error
              (fun _ e k v w l ->
                e, tr (`List [ `String "h"; S.key_to_json k; `Int v; `Int w ]) :: l)
              (get_cur ()) other []
          in
          error := e;
          res (`List (List.rev l))
        | [ `String "print" ] ->
          let e =
            S.print p !error
              (fun p e v ->
                let () =
                  Loggers.fprintf
                    (Remanent_parameters.get_logger p)
                    "%s=%i"
                    (Remanent_parameters.get_prefix p)
                    v
                in
                let () = Loggers.print_newline (Remanent_parameters.get_logger p) in
                let _ = tr (`Int v) in
                e)
              (get_cur ())
          in
          error := e;
          res `Null
        | [ `String "free_all" ] ->
          let e, t = S.free_all p !error (get_cur ()) in
          error := e;
          push t;
          res `Null
        | [ `String "expand_and_copy"; d ] ->
          let e, t = S.expand_and_copy p !error (get_cur ()) (S.dim_of_json d) in
          error := e;
          push t;
          res `Null
        | [ `String "goto"; j ] ->
          cur := Some !versions.(to_int j);
          res `Null
        | _ -> failwith "unknown storage op"
        with
        | Sys.Break -> raise Sys.Break
        | x ->
          res
            (`List
              [ `String "exn"; `String (Printexc.to_string x); `List (List.rev !partial) ]))
      ops
end

module R_int_storage = Run_storage (K_int_storage)
module R_nearly_inf = Run_storage (K_nearly_inf)
module R_quick_nearly_inf = Run_storage (K_quick_nearly_inf)
module R_quick_int_storage = Run_storage (K_quick_int_storage)
module R_int_int = Run_storage (K_int_int)
module R_nearly_inf_int_int = Run_storage (K_nearly_inf_int_int)
module R_nearly_inf_int_int_int = Run_storage (K_nearly_inf_int_int_int)

let handle_storage req =
  let ops = to_list (field "ops" req) in
  let run =
    match to_str (field "kind" req) with
    | "int_storage" -> R_int_storage.run
    | "nearly_inf" -> R_nearly_inf.run
    | "quick_nearly_inf" -> R_quick_nearly_inf.run
    | "quick_int_storage" -> R_quick_int_storage.run
    | "int_int" -> R_int_int.run
    | "nearly_inf_int_int" -> R_nearly_inf_int_int.run
    | "nearly_inf_int_int_int" -> R_nearly_inf_int_int_int.run
    | _ -> failwith "unknown storage kind"
  in
  run_session (fun p error results -> run ops p error results)

(* ---------------------------------------------------------------- *)
(* Map_wrapper (on Mods.IntSetMap, = LIS) *)

module LIS = Map_wrapper.Make (Mods.IntSetMap)
module LS = LIS.Set
module LM = LIS.Map
module P = Map_wrapper.Proj (LIS) (LIS)

module P2 =
  Map_wrapper.Proj2 (LIS) (LIS)
    (LIS)

(* a callback warning: logs ("test", line) when [v mod 3 = 0] *)
let cb_warn p e line v =
  if v mod 3 = 0 then
    fst (Exception.warn p e ("test", line, 0, 0) ~message:"cb" Exit ())
  else
    e

let set_json s = ints (LS.elements s)

let set_shape s =
  let l = ref [] in
  let _ =
    LS.for_all
      (fun x ->
        l := x :: !l;
        true)
      s
  in
  ints (List.rev !l)

let map_json m =
  `List (List.map (fun (k, v) -> `List [ `Int k; `Int v ]) (LM.bindings m))

let map_shape m =
  let l = ref [] in
  let _ =
    LM.for_all
      (fun k _ ->
        l := k :: !l;
        true)
      m
  in
  ints (List.rev !l)

let handle_setmap req =
  let ops = to_list (field "ops" req) in
  run_session (fun p error results ->
      let sets = Array.make 6 LS.empty in
      let maps = Array.make 6 LM.empty in
      let res r =
        let n =
          List.length (Exception_without_parameter.get_uncaught_exception_list !error)
        in
        results := `List [ r; `Int n ] :: !results
      in
      let set2 r f a b =
        let e, s = f p !error sets.(a) sets.(b) in
        error := e;
        sets.(r) <- s;
        res `Null
      in
      let map2 r f a b =
        let e, m = f p !error maps.(a) maps.(b) in
        error := e;
        maps.(r) <- m;
        res `Null
      in
      let trace = ref [] in
      let tr x = trace := x :: !trace in
      let get_trace () =
        let l = List.rev !trace in
        trace := [];
        `List l
      in
      let i = to_int in
      List.iter
        (fun op ->
          match to_list op with
          | [ `String "sadd"; r; x ] ->
            let e, s = LS.add p !error (i x) sets.(i r) in
            error := e;
            sets.(i r) <- s;
            res `Null
          | [ `String "sadd_nin"; r; x ] ->
            let e, s = LS.add_when_not_in p !error (i x) sets.(i r) in
            error := e;
            sets.(i r) <- s;
            res `Null
          | [ `String "sremove"; r; x ] ->
            let e, s = LS.remove p !error (i x) sets.(i r) in
            error := e;
            sets.(i r) <- s;
            res `Null
          | [ `String "sunion"; r; a; b ] -> set2 (i r) LS.union (i a) (i b)
          | [ `String "sdunion"; r; a; b ] -> set2 (i r) LS.disjoint_union (i a) (i b)
          | [ `String "sinter"; r; a; b ] -> set2 (i r) LS.inter (i a) (i b)
          | [ `String "sdiff"; r; a; b ] -> set2 (i r) LS.diff (i a) (i b)
          | [ `String "sminus"; r; a; b ] -> set2 (i r) LS.minus (i a) (i b)
          | [ `String "sfilter"; r; a ] ->
            sets.(i r) <- LS.filter (fun x -> x mod 2 = 0) sets.(i a);
            res `Null
          | [ `String "spartition"; r; r'; a ] ->
            let x, y = LS.partition (fun x -> x mod 3 = 0) sets.(i a) in
            sets.(i r) <- x;
            sets.(i r') <- y;
            res `Null
          | [ `String "sinfo"; r ] ->
            let s = sets.(i r) in
            let opt = function None -> `Null | Some x -> `Int x in
            let ex = ref [] in
            let b = LS.exists (fun x -> ex := x :: !ex; x mod 5 = 4) s in
            res
              (`List
                [
                  set_json s;
                  set_shape s;
                  `Int (LS.cardinal s);
                  opt (LS.choose s);
                  opt (LS.min_elt s);
                  opt (LS.max_elt s);
                  `Bool (LS.is_empty s);
                  `Bool (LS.is_singleton s);
                  `Bool b;
                  ints (List.rev !ex);
                  ints (LS.fold_inv (fun x l -> x :: l) s []);
                  ints (LS.fold (fun x l -> x :: l) s []);
                ])
          | [ `String "smem"; r; x ] -> res (`Bool (LS.mem (i x) sets.(i r)))
          | [ `String "scmp"; a; b ] ->
            res
              (`List
                [
                  `Int (LS.compare sets.(i a) sets.(i b));
                  `Bool (LS.equal sets.(i a) sets.(i b));
                  `Bool (LS.subset sets.(i a) sets.(i b));
                ])
          | [ `String "madd"; r; k; v ] ->
            let e, m = LM.add p !error (i k) (i v) maps.(i r) in
            error := e;
            maps.(i r) <- m;
            res `Null
          | [ `String "mover"; r; k; v ] ->
            let e, m = LM.overwrite p !error (i k) (i v) maps.(i r) in
            error := e;
            maps.(i r) <- m;
            res `Null
          | [ `String "maddo"; r; k; v ] ->
            let e, m = LM.add_or_overwrite p !error (i k) (i v) maps.(i r) in
            error := e;
            maps.(i r) <- m;
            res `Null
          | [ `String "mremove"; r; k ] ->
            (match LM.remove p !error (i k) maps.(i r) with
            | e, m ->
              error := e;
              maps.(i r) <- m;
              res `Null
            | exception e -> res (`String (Printexc.to_string e)))
          | [ `String "mremove_or_not"; r; k ] ->
            let e, m = LM.remove_or_not p !error (i k) maps.(i r) in
            error := e;
            maps.(i r) <- m;
            res `Null
          | [ `String "mupdate"; r; a; b ] -> map2 (i r) LM.update (i a) (i b)
          | [ `String "mmerge"; r; a; b ] -> map2 (i r) LM.merge (i a) (i b)
          | [ `String "munion"; r; a; b ] -> map2 (i r) LM.union (i a) (i b)
          | [ `String "mdiff"; r; r'; a; b ] ->
            let e, x, y = LM.diff p !error maps.(i a) maps.(i b) in
            error := e;
            maps.(i r) <- x;
            maps.(i r') <- y;
            res `Null
          | [ `String "mdiff_pred"; r; r'; a; b ] ->
            let e, x, y =
              LM.diff_pred p !error (fun x y -> x mod 2 = y mod 2) maps.(i a) maps.(i b)
            in
            error := e;
            maps.(i r) <- x;
            maps.(i r') <- y;
            res `Null
          | [ `String "mmap2"; r; a; b ] ->
            let e, m =
              LM.map2 p !error
                (fun p e v ->
                  tr (`List [ `String "f"; `Int v ]);
                  cb_warn p e 1 v, (v + 100) mod 1000)
                (fun p e v ->
                  tr (`List [ `String "g"; `Int v ]);
                  cb_warn p e 2 v, (v + 200) mod 1000)
                (fun p e v w ->
                  tr (`List [ `String "h"; `Int v; `Int w ]);
                  cb_warn p e 3 (v + w), ((v * 10) + w) mod 1000)
                maps.(i a) maps.(i b)
            in
            error := e;
            maps.(i r) <- m;
            res (get_trace ())
          | [ `String "mmap2z"; r; a; b ] ->
            let e, m =
              LM.map2z p !error
                (fun p e v w ->
                  tr (`List [ `String "h"; `Int v; `Int w ]);
                  cb_warn p e 3 (v + w), ((v * 10) + w) mod 1000)
                maps.(i a) maps.(i b)
            in
            error := e;
            maps.(i r) <- m;
            res (get_trace ())
          | [ `String "mfold2z"; a; b ] ->
            let e, l =
              LM.fold2z p !error
                (fun p e k v w l -> cb_warn p e 3 (v + w), `List [ `Int k; `Int v; `Int w ] :: l)
                maps.(i a) maps.(i b) []
            in
            error := e;
            res (`List (List.rev l))
          | [ `String "mfold2"; a; b ] ->
            let e, l =
              LM.fold2 p !error
                (fun p e k v l -> cb_warn p e 1 v, `List [ `String "f"; `Int k; `Int v ] :: l)
                (fun p e k v l -> cb_warn p e 2 v, `List [ `String "g"; `Int k; `Int v ] :: l)
                (fun p e k v w l ->
                  cb_warn p e 3 (v + w), `List [ `String "h"; `Int k; `Int v; `Int w ] :: l)
                maps.(i a) maps.(i b) []
            in
            error := e;
            res (`List (List.rev l))
          | [ `String "miter2"; a; b ] ->
            let e =
              LM.iter2 p !error
                (fun p e k v ->
                  tr (`List [ `String "f"; `Int k; `Int v ]);
                  cb_warn p e 1 v)
                (fun p e k v ->
                  tr (`List [ `String "g"; `Int k; `Int v ]);
                  cb_warn p e 2 v)
                (fun p e k v w ->
                  tr (`List [ `String "h"; `Int k; `Int v; `Int w ]);
                  cb_warn p e 3 (v + w))
                maps.(i a) maps.(i b)
            in
            error := e;
            res (get_trace ())
          | [ `String "mfold2_sparse"; a; b ] ->
            let e, l =
              LM.fold2_sparse p !error
                (fun p e k v w l -> cb_warn p e 3 (v + w), `List [ `Int k; `Int v; `Int w ] :: l)
                maps.(i a) maps.(i b) []
            in
            error := e;
            res (`List (List.rev l))
          | [ `String "miter2_sparse"; a; b ] ->
            let e =
              LM.iter2_sparse p !error
                (fun p e k v w ->
                  tr (`List [ `Int k; `Int v; `Int w ]);
                  cb_warn p e 3 (v + w))
                maps.(i a) maps.(i b)
            in
            error := e;
            res (get_trace ())
          | [ `String "mfind"; r; k ] ->
            let e, v = LM.find_option p !error (i k) maps.(i r) in
            error := e;
            res (match v with None -> `Null | Some v -> `Int v)
          | [ `String "mfind_default"; r; k ] ->
            let e, v = LM.find_default p !error (-1) (i k) maps.(i r) in
            error := e;
            res (`Int v)
          | [ `String "mfind_nl"; r; k ] ->
            let e, v = LM.find_option_without_logs p !error (i k) maps.(i r) in
            error := e;
            res (match v with None -> `Null | Some v -> `Int v)
          | [ `String "mfind_default_nl"; r; k ] ->
            let e, v = LM.find_default_without_logs p !error (-1) (i k) maps.(i r) in
            error := e;
            res (`Int v)
          | [ `String "mfold_restr"; s; r ] ->
            let e, l =
              LM.fold_restriction p !error
                (fun k v (e, l) -> cb_warn p e 4 v, `List [ `Int k; `Int v ] :: l)
                sets.(i s) maps.(i r) []
            in
            error := e;
            res (`List (List.rev l))
          | [ `String "mfold_restr_missing"; s; r ] ->
            let e, l =
              LM.fold_restriction_with_missing_associations p !error
                (fun k v (e, l) -> cb_warn p e 4 v, `List [ `Int k; `Int v ] :: l)
                (fun k (e, l) -> cb_warn p e 5 k, `Int k :: l)
                sets.(i s) maps.(i r) []
            in
            error := e;
            res (`List (List.rev l))
          | [ `String "minfo"; r ] ->
            let m = maps.(i r) in
            let fo = ref [] in
            let one = LM.filter_one (fun k v -> fo := k :: !fo; (k + v) mod 4 = 0) m in
            res
              (`List
                [
                  map_json m;
                  map_shape m;
                  (match LM.min_elt m with
                  | None -> `Null
                  | Some (k, v) -> `List [ `Int k; `Int v ]);
                  `Bool (LM.is_empty m);
                  (match one with
                  | None -> `Null
                  | Some (k, v) -> `List [ `Int k; `Int v ]);
                  ints (List.rev !fo);
                  ints (LM.fold (fun k v l -> (k + v) :: l) m []);
                  map_json (LM.mapi (fun k v -> k - v) m);
                  map_json (LM.map (fun v -> v * 2) m);
                ])
          | [ `String "mmem"; r; k ] -> res (`Bool (LM.mem (i k) maps.(i r)))
          | [ `String "mcmp"; a; b ] ->
            res
              (`List
                [
                  `Int (LM.compare compare maps.(i a) maps.(i b));
                  `Bool (LM.equal ( = ) maps.(i a) maps.(i b));
                ])
          | [ `String "mjson"; r ] ->
            res
              (LM.to_json ~lab_key:"k"
                 (fun k -> `Int k)
                 (fun v -> `Int v)
                 maps.(i r))
          | [ `String "mofjson"; r; j ] ->
            (match
               LM.of_json ~lab_value:"v"
                 (fun j -> match j with `Int k -> k | `Null -> raise Not_found | _ -> failwith "key")
                 (fun j -> match j with `Int k -> k | `Null -> raise Not_found | _ -> failwith "value")
                 j
             with
            | m ->
              maps.(i r) <- m;
              res `Null
            | exception e -> res (`String (Printexc.to_string e)))
          | [ `String "proj_map"; r; a ] ->
            let e, m =
              P.proj_map (fun k -> k mod 3) p !error 7 (fun x y -> ((x * 3) + y) mod 1000) maps.(i a)
            in
            error := e;
            maps.(i r) <- m;
            res `Null
          | [ `String "monadic_proj_map"; r; a ] ->
            let e, m =
              P.monadic_proj_map
                (fun p e k -> cb_warn p e 6 k, k mod 4)
                p !error 7
                (fun p e x y -> cb_warn p e 7 y, ((x * 3) + y) mod 1000)
                maps.(i a)
            in
            error := e;
            maps.(i r) <- m;
            res `Null
          | [ `String "monadic_proj_map_i"; r; a ] ->
            let e, m =
              P.monadic_proj_map_i
                (fun p e k -> cb_warn p e 6 k, k mod 4)
                p !error 7
                (fun p e x k y -> cb_warn p e 7 y, ((x * 3) + y + k) mod 1000)
                maps.(i a)
            in
            error := e;
            maps.(i r) <- m;
            res `Null
          | [ `String "proj_set"; r; a ] ->
            let e, s = P.proj_set (fun k -> k / 2) p !error sets.(i a) in
            error := e;
            sets.(i r) <- s;
            res `Null
          | [ `String "monadic_proj_set"; r; a ] ->
            let e, s =
              P.monadic_proj_set (fun p e k -> cb_warn p e 6 k, k / 3) p !error sets.(i a)
            in
            error := e;
            sets.(i r) <- s;
            res `Null
          | [ `String "partition_set"; a ] ->
            let e, m = P.partition_set (fun k -> k mod 3) p !error sets.(i a) in
            error := e;
            res
              (`List
                (List.map
                   (fun (k, s) -> `List [ `Int k; set_json s; set_shape s ])
                   (LM.bindings m)))
          | [ `String "monadic_partition_set"; a ] ->
            let e, m =
              P.monadic_partition_set
                (fun p e k -> cb_warn p e 6 k, k mod 4)
                p !error sets.(i a)
            in
            error := e;
            res
              (`List
                (List.map
                   (fun (k, s) -> `List [ `Int k; set_json s; set_shape s ])
                   (LM.bindings m)))
          | [ `String "proj2"; a ] ->
            let e, m =
              P2.proj2 p !error
                (fun k -> k mod 2)
                (fun k -> k mod 3)
                5
                (fun _ _ x y -> ((x * 2) + y) mod 1000)
                maps.(i a)
            in
            error := e;
            res
              (`List
                (List.map
                   (fun (k, s) -> `List [ `Int k; map_json s; map_shape s ])
                   (LM.bindings m)))
          | [ `String "proj2_monadic"; a ] ->
            let e, h, m =
              P2.proj2_monadic p !error 0
                (fun k -> k mod 2)
                (fun k -> k mod 3)
                5
                (fun p e h x y -> cb_warn p e 8 y, h + 1, ((x * 2) + y) mod 1000)
                maps.(i a)
            in
            error := e;
            res
              (`List
                (`Int h
                :: List.map
                     (fun (k, s) -> `List [ `Int k; map_json s; map_shape s ])
                     (LM.bindings m)))
          | _ -> failwith "unknown setmap op")
        ops)

(* ---------------------------------------------------------------- *)
(* Working_list, Union_find, Graphs, Hash, Dictionary, Misc_sa, Tools_kasa *)

module WL = Working_list.WlMake (struct
  type t = int

  let compare = compare
  let print = Format.pp_print_int
end)


let count_errors error =
  List.length (Exception_without_parameter.get_uncaught_exception_list error)

(* the generic loop: [f op] returns the result of one op *)
let session_ops req f =
  let ops = to_list (field "ops" req) in
  run_session (fun p error results ->
      List.iter
        (fun op ->
          let r =
            try f p error (to_list op) with
            | Sys.Break -> raise Sys.Break
            | x -> `List [ `String "exn"; `String (Printexc.to_string x) ]
          in
          results := `List [ r; `Int (count_errors !error) ] :: !results)
        ops)

let handle_wl req =
  let wl = ref WL.empty in
  session_ops req (fun p error op ->
      match op with
      | [ `String "push"; x ] ->
        let e, w = WL.push p !error (to_int x) !wl in
        error := e;
        wl := w;
        `Null
      | [ `String "pop" ] ->
        let e, (x, w) = WL.pop p !error !wl in
        error := e;
        wl := w;
        (match x with None -> `Null | Some x -> `Int x)
      | [ `String "fold" ] -> ints (List.rev (WL.fold_left (fun l x -> x :: l) [] !wl))
      | [ `String "is_empty" ] -> `Bool (WL.is_empty !wl)
      | [ `String "print" ] ->
        WL.print_wl p !wl;
        `Null
      | _ -> failwith "unknown wl op")

module Run_uf (S : Int_storage.Storage with type key = int and type dimension = int) = struct
  module U = Union_find.Make (S)

  let run req =
    let t = ref None in
    let get () = match !t with Some t -> t | None -> failwith "no uf" in
    session_ops req (fun p error op ->
        match op with
        | [ `String "create"; n ] ->
          let e, u = U.create p !error (to_int n) in
          error := e;
          t := Some u;
          `Null
        | [ `String "union_list"; l ] ->
          let e, u = U.union_list p !error (get ()) (List.map to_int (to_list l)) in
          error := e;
          t := Some u;
          `Null
        | [ `String "rep"; k ] ->
          let e, u, r = U.get_representent p !error (to_int k) (get ()) in
          error := e;
          t := Some u;
          `Int r
        | [ `String "iter" ] ->
          let l = ref [] in
          let e =
            U.iteri p !error
              (fun _ e k v ->
                l := `List [ `Int k; `Int v ] :: !l;
                e)
              (get ())
          in
          error := e;
          `List (List.rev !l)
        | _ -> failwith "unknown uf op")
end

module RUF = Run_uf (Int_storage.Nearly_inf_Imperatif)
module RUFQ = Run_uf (Int_storage.Quick_Nearly_inf_Imperatif)

let handle_graph req =
  session_ops req (fun p error op ->
      match op with
      | [ `String "bridges"; nodes; edges; `Bool trace ] ->
        let p = Remanent_parameters.set_trace p trace in
        let nodes = List.map (fun x -> Graphs.node_of_int (to_int x)) (to_list nodes) in
        let edges =
          List.map
            (fun e ->
              match to_list e with
              | [ a; l; b ] ->
                Graphs.node_of_int (to_int a), to_int l, Graphs.node_of_int (to_int b)
              | _ -> failwith "edge")
            (to_list edges)
        in
        let e, g =
          Graphs.create p !error (fun i -> "n" ^ string_of_int (Graphs.int_of_node i)) nodes edges
        in
        let e, low, pre, on_stack, scc, bridges =
          Graphs.add_bridges
            (fun (a, l, b) acc -> `List [ `String a; `Int l; `String b ] :: acc)
            p e
            (fun s -> s)
            string_of_int g []
        in
        let dims =
          let d a =
            let _, n = Graphs.Nodearray.dimension p e a in
            `Int n
          in
          `List [ d low; d pre; d scc; (let _, n = Graphs.Nodearray.dimension p e on_stack in `Int n) ]
        in
        error := e;
        `List [ `List (List.rev bridges); dims ]
      | [ `String "scc"; nodes; edges; `Bool trace ] ->
        let p = Remanent_parameters.set_trace p trace in
        let nodes = List.map (fun x -> Graphs.node_of_int (to_int x)) (to_list nodes) in
        let edges =
          List.map
            (fun e ->
              match to_list e with
              | [ a; l; b ] ->
                Graphs.node_of_int (to_int a), to_int l, Graphs.node_of_int (to_int b)
              | _ -> failwith "edge")
            (to_list edges)
        in
        let e, g = Graphs.create p !error (fun i -> "n" ^ string_of_int (Graphs.int_of_node i)) nodes edges in
        let e, _, _, _, scc = Graphs.compute_scc p e (fun s -> s) g in
        error := e;
        `List (List.map (fun l -> ints (List.map Graphs.int_of_node l)) scc)
      | _ -> failwith "unknown graph op")

module IntOrd = struct
  type t = int

  let compare = compare
  let print = Format.pp_print_int
end

module H = Hash.Hash_of_Ord (IntOrd)
module D = Dictionary.Dictionary_of_Ord (IntOrd)

let handle_hash req =
  let h = ref (H.create 0) in
  session_ops req (fun p error op ->
      let set f k v i =
        let e, x = f p !error (to_int k) (to_int v) (to_int i) !h in
        error := e;
        h := x;
        `Null
      in
      let opt = function None -> `Null | Some (i, a) -> `List [ `Int i; `Int a ] in
      match op with
      | [ `String "add"; k; v; i ] -> set H.add k v i
      | [ `String "overwrite"; k; v; i ] -> set H.overwrite k v i
      | [ `String "add_or_overwrite"; k; v; i ] -> set H.add_or_overwrite k v i
      | [ `String "find"; k ] ->
        let e, x = H.find_option p !error (to_int k) !h in
        error := e;
        opt x
      | [ `String "find_nl"; k ] ->
        let e, x = H.find_option_without_logs p !error (to_int k) !h in
        error := e;
        opt x
      | [ `String "iter" ] ->
        let l = ref [] in
        H.iter (fun k a i -> l := `List [ `Int k; `Int a; `Int i ] :: !l) !h;
        `List (List.rev !l)
      | [ `String "fold" ] ->
        `List
          (List.rev (H.fold (fun k a i l -> `List [ `Int k; `Int a; `Int i ] :: l) !h []))
      | _ -> failwith "unknown hash op")

let handle_dict req =
  let d = ref (D.init ()) in
  let last = ref "" in
  session_ops req (fun p error op ->
      let alloc f v asso =
        let e, r = f p !error compare (to_int v) asso (fun i -> 2 * i) !d in
        error := e;
        match r with
        | None -> `Null
        | Some (k, a, b, d') ->
          d := d';
          last := a;
          `List [ `Int k; `String a; `Int b ]
      in
      match op with
      | [ `String "member"; v ] ->
        let e, b = D.member p !error (to_int v) !d in
        error := e;
        `Bool b
      | [ `String "allocate"; v; a ] -> alloc D.allocate v (to_str a)
      | [ `String "allocate_last"; v ] -> alloc D.allocate v !last
      | [ `String "allocate_uniquely"; v; a ] -> alloc D.allocate_uniquely v (to_str a)
      | [ `String "allocate_uniquely_last"; v ] -> alloc D.allocate_uniquely v !last
      | [ `String "allocate_bool"; v; a ] ->
        let e, (b, r) = D.allocate_bool p !error compare (to_int v) (to_str a) (fun i -> 2 * i) !d in
        error := e;
        (match r with
        | None -> `List [ `Bool b; `Null ]
        | Some (k, a, b', d') ->
          d := d';
          last := a;
          `List [ `Bool b; `List [ `Int k; `String a; `Int b' ] ])
      | [ `String "unsafe_allocate"; v; a ] ->
        let e, (k, a, b, d') =
          D.unsafe_allocate p !error (to_int v) (to_str a) (fun i -> 2 * i) !d
        in
        error := e;
        d := d';
        last := a;
        `List [ `Int k; `String a; `Int b ]
      | [ `String "translate"; k ] ->
        let e, r = D.translate p !error (to_int k) !d in
        error := e;
        (match r with
        | None -> `Null
        | Some (v, a, b) -> `List [ `Int v; `String a; `Int b ])
      | [ `String "stabilize" ] ->
        d := D.stabilize !d;
        `Null
      | [ `String "iter" ] ->
        let l = ref [] in
        let e =
          D.iter p !error
            (fun _ e k v a b ->
              l := `List [ `Int k; `Int v; `String a; `Int b ] :: !l;
              e)
            !d
        in
        error := e;
        `List (List.rev !l)
      | [ `String "last_entry" ] ->
        let e, k = D.last_entry p !error !d in
        error := e;
        `Int k
      | [ `String "fold" ] ->
        `List
          (List.rev
             (D.fold
                (fun v (a, b) k l -> `List [ `Int v; `String a; `Int b; `Int k ] :: l)
                !d []))
      | _ -> failwith "unknown dict op")

let handle_misc req =
  session_ops req (fun p error op ->
      match op with
      | [ `String "inter_list"; a; b ] ->
        ints (Misc_sa.inter_list compare (List.map to_int (to_list a)) (List.map to_int (to_list b)))
      | [ `String "list_0_n"; k ] -> ints (Misc_sa.list_0_n (to_int k))
      | [ `String "list_minus"; a; b ] ->
        ints (Misc_sa.list_minus (List.map to_int (to_list a)) (List.map to_int (to_list b)))
      | [ `String "fetch_array"; i; a ] ->
        let arr =
          Array.of_list
            (List.map (function `Null -> None | x -> Some (to_int x)) (to_list a))
        in
        `Int (Misc_sa.fetch_array (to_int i) arr (-7))
      | [ `String "sorted_parts"; n; l ] ->
        `List (List.map ints (Tools_kasa.sorted_parts_of_list (to_int n) (List.map to_int (to_list l))))
      | [ `String "sort_list"; l ] ->
        let e, l =
          Tools_kasa.sort_list
            (fun p e (a, b) -> cb_warn p e 9 b, a)
            p !error
            (List.map (fun x -> match to_list x with [ a; b ] -> to_int a, to_int b | _ -> failwith "pair") (to_list l))
        in
        error := e;
        `List (List.map (fun (a, b) -> `List [ `Int a; `Int b ]) l)
      | [ `String "escape"; s ] -> `String (esc_bytes (Tools_kasa.escape_label_in_dot (to_str s)))
      | [ `String "dot_id"; s ] ->
        let _, s = Tools_kasa.make_id_compatible_with_dot_format p () (to_str s) in
        `String (esc_bytes s)
      | [ `String "print_comma"; `Bool b; s ] ->
        Misc_sa.print_comma p b (to_str s);
        `Null
      | [ `String "trace"; `Bool b; s ] ->
        let p = Remanent_parameters.set_trace p b in
        Misc_sa.trace p (fun () -> to_str s);
        `Null
      | [ `String "array_of_list"; l ] ->
        let e, a =
          Misc_sa.array_of_list Int_storage.Nearly_inf_Imperatif.create
            Int_storage.Nearly_inf_Imperatif.set p !error
            (List.map to_int (to_list l))
        in
        error := e;
        let e, l =
          Int_storage.Nearly_inf_Imperatif.fold p !error (fun _ e k v l -> e, `List [ `Int k; `Int v ] :: l) a []
        in
        error := e;
        `List (List.rev l)
      | _ -> failwith "unknown misc op")

(* ---------------------------------------------------------------- *)

let handle req =
  match field "cmd" req with
  | `String "storage" -> handle_storage req
  | `String "setmap" -> handle_setmap req
  | `String "wl" -> handle_wl req
  | `String "uf" -> RUF.run req
  | `String "ufq" -> RUFQ.run req
  | `String "graph" -> handle_graph req
  | `String "hash" -> handle_hash req
  | `String "dict" -> handle_dict req
  | `String "misc" -> handle_misc req
  | _ -> failwith "unknown cmd"

let () =
  try
    while true do
      let line = input_line stdin in
      let resp =
        try handle (Yojson.Basic.from_string line)
        with e -> `Assoc [ "error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string resp);
      print_newline ()
    done
  with End_of_file -> ()
