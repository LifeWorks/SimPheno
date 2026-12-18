(* Phase 8c1 oracle: the numerical domains of KaSa's counters analysis
   (core/KaSa_rep/abstract_domains/numerical_domains: Mat_inter.Mat_int,
   Octo.Octo, Non_rel.Non_rel), driven by operation sequences
   (docs/rust-rewrite/PLAN.md, Phase 8c).

   One JSON request per line on stdin, one JSON answer per line on stdout.

   {"cmd":"num", "domain":"mi"|"oct"|"nr", "trace": BOOL, "ops":[OP...]}

   A variable is ["B", site, state] | ["S", site] | ["C", site] | ["A"]
   (Occu1.Bool / Site / Counter / Affine_cst). Values are kept in
   registers (0, 1, ...); an operation that yields a value appends it
   (an [option] that is [None] appends nothing). OP:
     ["create"]                        MI.create parameters 10
     ["compt", [VAR...]]               MI.compt_of_var_list
     ["copy", R]  ["solve_all", R]
     ["push", R, VAR, NUM, DEN]
     ["guard", R, [[VAR, "<="|"<"|">"|">="|"=", INT]...]]
     ["union"|"merge"|"widen"|"union_incr", R1, R2]
     ["solve_inf"|"plonge"|"abstract_away", R, [VAR...]]
     ["interval"|"string"|"is_vide"|"is_infinite", R, VAR]
     ["list_var", R]  ["affiche", R]   (MI.affiche_mat)
   Answer: {"results": [STRING per op], "out", "err" (the bytes written on
   stdout / stderr), "errors": the final error log}. An exception of an
   operation gives "exn: Printexc.to_string" and the sequence goes on. *)

let capture f =
  let () = Format.pp_print_flush Format.std_formatter () in
  let () = Format.pp_print_flush Format.err_formatter () in
  let () = flush stdout and () = flush stderr in
  let tmp_out = Filename.temp_file "oracle_kasa" ".out" in
  let tmp_err = Filename.temp_file "oracle_kasa" ".err" in
  let fd_out = Unix.openfile tmp_out [ Unix.O_WRONLY; Unix.O_TRUNC ] 0o600 in
  let fd_err = Unix.openfile tmp_err [ Unix.O_WRONLY; Unix.O_TRUNC ] 0o600 in
  let save_out = Unix.dup Unix.stdout and save_err = Unix.dup Unix.stderr in
  let () = Unix.dup2 fd_out Unix.stdout and () = Unix.dup2 fd_err Unix.stderr in
  let restore () =
    let () = Format.pp_print_flush Format.std_formatter () in
    let () = Format.pp_print_flush Format.err_formatter () in
    let () = flush stdout and () = flush stderr in
    let () = Unix.dup2 save_out Unix.stdout and () = Unix.dup2 save_err Unix.stderr in
    List.iter Unix.close [ fd_out; fd_err; save_out; save_err ]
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
  let o = read tmp_out and e = read tmp_err in
  r, o, e

module type MI = Mat_inter.Mat_inter with type var = Occu1.trans

let to_int = Yojson.Basic.Util.to_int
let to_list = Yojson.Basic.Util.to_list

let var_of_json j =
  match to_list j with
  | [ `String "B"; s; st ] ->
    Occu1.Bool
      (Ckappa_sig.site_name_of_int (to_int s), Ckappa_sig.state_index_of_int (to_int st))
  | [ `String "S"; s ] -> Occu1.Site (Ckappa_sig.site_name_of_int (to_int s))
  | [ `String "C"; s ] -> Occu1.Counter (Ckappa_sig.site_name_of_int (to_int s))
  | _ -> Occu1.Affine_cst

let op_of_string = function
  | "<=" -> Counters_domain_type.LTEQ
  | "<" -> Counters_domain_type.LT
  | ">" -> Counters_domain_type.GT
  | ">=" -> Counters_domain_type.GTEQ
  | _ -> Counters_domain_type.EQ

let string_of_ff = function
  | Fraction.Frac f -> Fraction.string_of f
  | Fraction.Infinity -> "+oo"
  | Fraction.Minfinity -> "-oo"
  | Fraction.Unknown -> "?"

(* Matrices.Matrice.merge does not terminate (UB-117) when the rows of
   its first matrix are exhausted while the current row of the second one
   has no pivot: such merges answer "loop" (on both sides) instead. *)
let merge_loops m m2 =
  let module X = Matrices.Matrice in
  let n1 = X.n_ligne m and n2 = X.n_ligne m2 in
  let piv m k = try Some (X.pivot m k) with _ -> None in
  let rec aux k1 k2 =
    if k2 > n2 && k1 > n1 then false
    else
      let avant =
        match piv m k1, piv m2 k2 with
        | None, None -> true
        | None, _ -> false
        | _, None -> true
        | Some a, Some b -> Occu1.po a b
      in
      if avant then
        if k1 > n1 then true else aux (k1 + 1) k2
      else aux k1 (k2 + 1)
  in
  aux 1 1

let mat_of (p : 'a) : Matrices.Matrice.matrice = Obj.obj (Obj.field (Obj.repr p) 0)

let run_domain ?(is_mi = false) (module M : MI) parameters error ops =
  let regs = ref [||] in
  let add x =
    regs := Array.append !regs [| x |];
    Printf.sprintf "r%d" (Array.length !regs - 1)
  in
  let reg j = !regs.(to_int j) in
  let opt = function
    | Some x -> add x
    | None -> "none"
  in
  let vars j = List.map var_of_json (to_list j) in
  let one op =
    match to_list op with
    | [ `String "create" ] -> add (M.create parameters 10)
    | [ `String "compt"; l ] ->
      let e, x = M.compt_of_var_list parameters !error (vars l) in
      error := e;
      add x
    | [ `String "copy"; r ] ->
      let e, x = M.copy parameters !error (reg r) in
      error := e;
      add x
    | [ `String "solve_all"; r ] ->
      let e, x = M.solve_all parameters !error (reg r) in
      error := e;
      opt x
    | [ `String "push"; r; v; n; d ] ->
      let e, x =
        M.push parameters !error (reg r) (var_of_json v)
          { Fraction.num = to_int n; Fraction.den = to_int d }
      in
      error := e;
      add x
    | [ `String "guard"; r; l ] ->
      let l =
        List.map
          (fun t ->
            match to_list t with
            | [ v; `String o; i ] -> var_of_json v, op_of_string o, to_int i
            | _ -> failwith "bad guard")
          (to_list l)
      in
      let e, x = M.guard parameters !error (reg r) l in
      error := e;
      opt x
    | [ `String "union"; r1; r2 ] ->
      let e, x = M.union parameters !error (reg r1) (reg r2) in
      error := e;
      add x
    | [ `String "merge"; r1; r2 ]
      when is_mi && merge_loops (mat_of (reg r1)) (mat_of (reg r2)) ->
      "loop"
    | [ `String "merge"; r1; r2 ] ->
      let e, x = M.merge parameters !error (reg r1) (reg r2) in
      error := e;
      opt x
    | [ `String "widen"; r1; r2 ] ->
      let e, (x, b) = M.widen parameters !error (reg r1) (reg r2) in
      error := e;
      add x ^ " " ^ string_of_bool b
    | [ `String "union_incr"; r1; r2 ] ->
      let e, (x, b) = M.union_incr parameters !error (reg r1) (reg r2) in
      error := e;
      add x ^ " " ^ string_of_bool b
    | [ `String "solve_inf"; r; l ] ->
      let e, x = M.solve_inf parameters !error (reg r) (vars l) in
      error := e;
      opt x
    | [ `String "plonge"; r; l ] ->
      let e, x = M.plonge parameters !error (reg r) (vars l) in
      error := e;
      add x
    | [ `String "abstract_away"; r; l ] ->
      let e, x = M.abstract_away parameters !error (reg r) (vars l) in
      error := e;
      add x
    | [ `String "interval"; r; v ] ->
      let e, x = M.interval_of_pro parameters !error (reg r) (var_of_json v) in
      error := e;
      (match x with
      | None -> "none"
      | Some (a, b) -> string_of_ff a ^ " " ^ string_of_ff b)
    | [ `String "string"; r; v ] ->
      let e, s = M.string_of_pro parameters !error (reg r) (var_of_json v) in
      error := e;
      s
    | [ `String "is_vide"; r; v ] ->
      string_of_bool (M.is_vide (reg r) (var_of_json v))
    | [ `String "is_infinite"; r; v ] ->
      string_of_bool (M.is_infinite (reg r) (var_of_json v))
    | [ `String "list_var"; r ] ->
      String.concat ","
        (List.map Occu1.string_of_trans (M.list_var parameters (reg r)))
    | [ `String "affiche"; r ] ->
      let e = M.affiche_mat parameters !error (reg r) in
      error := e;
      "ok"
    | _ -> failwith "bad op"
  in
  List.map
    (fun op ->
      let s =
        try one op with
        | Stack_overflow -> "exn: Stack_overflow"
        | e -> "exn: " ^ Printexc.to_string e
      in
      let () = Loggers.flush_logger (Remanent_parameters.get_logger parameters) in
      let () = flush stdout in
      `String s)
    ops

let num req =
  let field = Yojson.Basic.Util.member in
  let () =
    Config.trace := (match field "trace" req with `Bool b -> b | _ -> false)
  in
  let parameters =
    Remanent_parameters.get_parameters ~called_from:Remanent_parameters_sig.KaSa
      ()
  in
  let error = ref Exception.empty_exceptions_caught_and_uncaught in
  let m =
    match field "domain" req with
    | `String "oct" -> (module Octo.Octo : MI)
    | `String "nr" -> (module Non_rel.Non_rel : MI)
    | _ -> (module Mat_inter.Mat_int : MI)
  in
  let ops = to_list (field "ops" req) in
  let is_mi =
    match field "domain" req with `String ("oct" | "nr") -> false | _ -> true
  in
  let r, out, err =
    capture (fun () -> run_domain ~is_mi m parameters error ops)
  in
  let results =
    match r with
    | Ok l -> l
    | Error e -> [ `String ("fatal: " ^ Printexc.to_string e) ]
  in
  `Assoc
    [
      "results", `List results;
      "out", `String out;
      "err", `String err;
      "errors", Exception_without_parameter.to_json !error;
    ]

let () =
  try
    while true do
      let line = input_line stdin in
      let answer =
        try
          let req = Yojson.Basic.from_string line in
          match Yojson.Basic.Util.member "cmd" req with
          | `String "num" -> num req
          | _ -> `Assoc [ "error", `String "unknown cmd" ]
        with e -> `Assoc [ "error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string answer);
      print_newline ()
    done
  with End_of_file -> ()
