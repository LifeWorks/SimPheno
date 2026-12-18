(* Phase 8c1 oracle: KaSa's multi-valued BDUs (core/KaSa_rep/abstract_domains/
   mvbdu, through the Mvbdu_wrapper interfaces, as the analyses use them;
   docs/rust-rewrite/PLAN.md, Phase 8c).

   One JSON request per line on stdin, one JSON answer per line on stdout.

   {"cmd": "mvbdu", "mode": "plain"|"opt"|"int", "ops": [OP, ...]}

   "plain" runs Mvbdu_wrapper.Mvbdu, "opt" Mvbdu_wrapper.Optimized_Mvbdu
   (each request starts with M.reset, M.mvbdu_false, M.mvbdu_true: the
   state of M.init); "int" resets Ckappa_sig.Views_bdu (the same module) and runs Ckappa_sig.Views_intbdu after import_handler. Registers: m
   (mvbdus: m0 = false, m1 = true), a (association lists), n (renaming
   lists, not printed), v
   (variables lists), r (range lists), h (saved handlers). Each OP is a
   list [NAME, args...]; its result (a value, or what it printed) is
   appended to "results"; a new mvbdu or list is also printed with
   M.print / print_association_list / print_variables_list (ranges:
   their hash and extensional description). See oracle_mvbdu.rs (the
   generator) for the op list. Answer: {"results": [...], "out": stdout
   of the whole request, "errors": the final error log} or "exn". *)

let capture f =
  let () = Format.pp_print_flush Format.std_formatter () in
  let () = flush stdout and () = flush stderr in
  let tmp_out = Filename.temp_file "oracle_mvbdu" ".out" in
  let fd_out = Unix.openfile tmp_out [ Unix.O_WRONLY; Unix.O_TRUNC ] 0o600 in
  let save_out = Unix.dup Unix.stdout in
  let () = Unix.dup2 fd_out Unix.stdout in
  let restore () =
    let () = Format.pp_print_flush Format.std_formatter () in
    let () = flush stdout in
    let () = Unix.dup2 save_out Unix.stdout in
    List.iter Unix.close [ fd_out; save_out ]
  in
  let r = try Ok (f ()) with e -> Error e in
  let () = restore () in
  let ic = open_in_bin tmp_out in
  let s = really_input_string ic (in_channel_length ic) in
  close_in ic;
  Sys.remove tmp_out;
  r, s

open Yojson.Basic.Util

let ints l = List.map to_int (to_list l)
let pairs l = List.map (fun x -> match to_list x with [ a; b ] -> to_int a, to_int b | _ -> failwith "pair") (to_list l)
let opt x = match x with `Null -> None | x -> Some (to_int x)
let ranges l =
  List.map
    (fun x ->
      match to_list x with
      | [ a; b ] -> (match to_list b with [ lo; hi ] -> to_int a, (opt lo, opt hi) | _ -> failwith "range")
      | _ -> failwith "range")
    (to_list l)
let jopt = function None -> `Null | Some i -> `Int i
let jpairs l = `List (List.map (fun (a, b) -> `List [ `Int a; `Int b ]) l)
let jranges l = `List (List.map (fun (a, (b, c)) -> `List [ `Int a; `List [ jopt b; jopt c ] ]) l)

let rec formula = function
  | Logical_formulae.P a -> "P" ^ string_of_int a
  | Logical_formulae.NOT a -> "(not " ^ formula a ^ ")"
  | Logical_formulae.IMPLY (a, b) -> "(" ^ formula a ^ " => " ^ formula b ^ ")"
  | Logical_formulae.AND (a, b) -> "(" ^ formula a ^ " and " ^ formula b ^ ")"
  | Logical_formulae.OR (a, b) -> "(" ^ formula a ^ " or " ^ formula b ^ ")"
  | Logical_formulae.False -> "F"
  | Logical_formulae.True -> "T"

module Run (M : Mvbdu_wrapper.Mvbdu with type key = int and type value = int) =
struct
  let run parameters ops =
    let error = ref Exception.empty_exceptions_caught_and_uncaught in
    let e, h = M.reset parameters !error in
    let handler = ref h in
    let () = error := e in
    let lift f =
      let e, h, x = f parameters !handler !error in
      error := e;
      handler := h;
      x
    in
    let m = ref [||] and a = ref [||] and v = ref [||] and r = ref [||] and hs = ref [||] and n = ref [||] in
    let push reg x = reg := Array.append !reg [| x |] in
    let results = ref [] in
    let res x = results := x :: !results in
    let new_m x = push m x; M.print parameters x; res (`String "m") in
    let new_a x = push a x; M.print_association_list parameters x; res (`Int (M.hash_of_association_list x)) in
    let new_v x = push v x; M.print_variables_list parameters x; res (`Int (M.hash_of_variables_list x)) in
    let new_r x =
      push r x;
      let l = lift (fun p h e -> M.extensional_of_range_list p h e x) in
      res (`List [ `Int (M.hash_of_range_list x); jranges l ])
    in
    let () = new_m (lift M.mvbdu_false) in
    let () = new_m (lift M.mvbdu_true) in
    let new_n x = push n x; res (`String "n") in
    let mm i = !m.(to_int i) and aa i = !a.(to_int i) and vv i = !v.(to_int i) and rr i = !r.(to_int i) and nn i = !n.(to_int i) in
    let un f i = new_m (lift (fun p h e -> f p h e (mm i))) in
    let bin f i j = new_m (lift (fun p h e -> f p h e (mm i) (mm j))) in
    List.iter
      (fun op ->
        match to_list op with
        | [ `String "true" ] -> new_m (lift M.mvbdu_true)
        | [ `String "false" ] -> new_m (lift M.mvbdu_false)
        | [ `String "not"; i ] -> un M.mvbdu_not i
        | [ `String "id"; i ] -> un M.mvbdu_id i
        | [ `String "unary_true"; i ] -> un M.mvbdu_unary_true i
        | [ `String "unary_false"; i ] -> un M.mvbdu_unary_false i
        | [ `String "and"; i; j ] -> bin M.mvbdu_and i j
        | [ `String "or"; i; j ] -> bin M.mvbdu_or i j
        | [ `String "xor"; i; j ] -> bin M.mvbdu_xor i j
        | [ `String "nand"; i; j ] -> bin M.mvbdu_nand i j
        | [ `String "nor"; i; j ] -> bin M.mvbdu_nor i j
        | [ `String "imply"; i; j ] -> bin M.mvbdu_imply i j
        | [ `String "rev_imply"; i; j ] -> bin M.mvbdu_rev_imply i j
        | [ `String "equiv"; i; j ] -> bin M.mvbdu_equiv i j
        | [ `String "nimply"; i; j ] -> bin M.mvbdu_nimply i j
        | [ `String "nrev_imply"; i; j ] -> bin M.mvbdu_nrev_imply i j
        | [ `String "bi_true"; i; j ] -> bin M.mvbdu_bi_true i j
        | [ `String "bi_false"; i; j ] -> bin M.mvbdu_bi_false i j
        | [ `String "fst"; i; j ] -> bin M.mvbdu_fst i j
        | [ `String "snd"; i; j ] -> bin M.mvbdu_snd i j
        | [ `String "nfst"; i; j ] -> bin M.mvbdu_nfst i j
        | [ `String "nsnd"; i; j ] -> bin M.mvbdu_nsnd i j
        | [ `String "equal"; i; j ] -> res (`Bool (M.equal (mm i) (mm j)))
        | [ `String "subseteq"; i; j ] -> res (`Bool (lift (fun p h e -> M.mvbdu_subseteq p h e (mm i) (mm j))))
        | [ `String "redefine"; i; k ] -> new_m (lift (fun p h e -> M.mvbdu_redefine p h e (mm i) (aa k)))
        | [ `String "redefine_range"; i; k ] -> new_m (lift (fun p h e -> M.mvbdu_redefine_range p h e (mm i) (rr k)))
        | [ `String "rename"; i; k ] -> new_m (lift (fun p h e -> M.mvbdu_rename p h e (mm i) (nn k)))
        | [ `String "keep"; i; k ] -> new_m (lift (fun p h e -> M.mvbdu_project_keep_only p h e (mm i) (vv k)))
        | [ `String "keep_t"; t; i; k ] ->
          new_m (lift (fun p h e -> M.mvbdu_project_keep_only_with_threshold p h e ~threshold:(to_int t) (mm i) (vv k)))
        | [ `String "away"; i; k ] -> new_m (lift (fun p h e -> M.mvbdu_project_abstract_away p h e (mm i) (vv k)))
        | [ `String "of_asso"; k ] -> new_m (lift (fun p h e -> M.mvbdu_of_hconsed_asso p h e (aa k)))
        | [ `String "of_range"; k ] -> new_m (lift (fun p h e -> M.mvbdu_of_hconsed_range p h e (rr k)))
        | [ `String "of_asso_list"; `Int kind; l ] ->
          let f = match kind with 0 -> M.mvbdu_of_association_list | 1 -> M.mvbdu_of_sorted_association_list | _ -> M.mvbdu_of_reverse_sorted_association_list in
          new_m (lift (fun p h e -> f p h e (pairs l)))
        | [ `String "of_range_list"; `Int kind; l ] ->
          let f = match kind with 0 -> M.mvbdu_of_range_list | 1 -> M.mvbdu_of_sorted_range_list | _ -> M.mvbdu_of_reverse_sorted_range_list in
          new_m (lift (fun p h e -> f p h e (ranges l)))
        | [ `String "build_asso"; `Int kind; l ] ->
          let f = match kind with 0 -> M.build_association_list | 1 -> M.build_sorted_association_list | _ -> M.build_reverse_sorted_association_list in
          new_a (lift (fun p h e -> f p h e (pairs l)))
        | [ `String "build_ren"; `Int kind; l ] ->
          let f = match kind with 0 -> M.build_renaming_list | 1 -> M.build_sorted_renaming_list | _ -> M.build_reverse_sorted_renaming_list in
          new_n (lift (fun p h e -> f p h e (pairs l)))
        | [ `String "build_range"; `Int kind; l ] ->
          let f = match kind with 0 -> M.build_range_list | 1 -> M.build_sorted_range_list | _ -> M.build_reverse_sorted_range_list in
          new_r (lift (fun p h e -> f p h e (ranges l)))
        | [ `String "build_vars"; `Int kind; l ] ->
          let f = match kind with 0 -> M.build_variables_list | 1 -> M.build_sorted_variables_list | _ -> M.build_reverse_sorted_variables_list in
          new_v (lift (fun p h e -> f p h e (ints l)))
        | [ `String "empty_asso" ] -> new_a (lift M.empty_association_list)
        | [ `String "empty_ren" ] -> new_n (lift M.empty_renaming_list)
        | [ `String "empty_range" ] -> new_r (lift M.empty_range_list)
        | [ `String "empty_vars" ] -> new_v (lift M.empty_variables_list)
        | [ `String "overwrite"; i; j ] -> new_a (lift (fun p h e -> M.overwrite_association_lists p h e (aa i) (aa j)))
        | [ `String "merge"; i; j ] -> new_v (lift (fun p h e -> M.merge_variables_lists p h e (vv i) (vv j)))
        | [ `String "nbr"; i ] -> res (`Int (lift (fun p h e -> M.nbr_variables p h e (vv i))))
        | [ `String "ext_vars"; i ] ->
          res (`List (List.map (fun x -> `Int x) (lift (fun p h e -> M.extensional_of_variables_list p h e (vv i)))))
        | [ `String "ext_asso"; i ] -> res (jpairs (lift (fun p h e -> M.extensional_of_association_list p h e (aa i))))
        | [ `String "ext_range"; i ] -> res (jranges (lift (fun p h e -> M.extensional_of_range_list p h e (rr i))))
        | [ `String "ext_mvbdu"; i ] ->
          res (`List (List.map jpairs (lift (fun p h e -> M.extensional_of_mvbdu p h e (mm i)))))
        | [ `String "param"; t; i ] ->
          let l = lift (fun p h e -> M.parametric_conditions_of_mvbdu p h e ~threshold:(to_int t) (mm i)) in
          res (`List (List.map (fun (l, b) -> M.print parameters b; jpairs l) l))
        | [ `String "vars_of"; i ] -> new_v (lift (fun p h e -> M.variables_list_of_mvbdu p h e (mm i)))
        | [ `String "vars_of_t"; t; i ] ->
          new_v (lift (fun p h e -> M.variables_list_of_mvbdu_with_threshold p h e ~threshold:(to_int t) (mm i)))
        | [ `String "cart_abs"; i ] ->
          let l = lift (fun p h e -> M.mvbdu_cartesian_abstraction p h e (mm i)) in
          List.iter new_m l; res (`Int (List.length l))
        | [ `String "cart_abs_t"; t; i ] ->
          let l = lift (fun p h e -> M.mvbdu_cartesian_abstraction_with_threshold p h e ~threshold:(to_int t) (mm i)) in
          List.iter new_m l; res (`Int (List.length l))
        | [ `String "cart_dec"; i; k ] ->
          let o, l = lift (fun p h e -> M.mvbdu_cartesian_decomposition_depth p h e (mm i) (to_int k)) in
          (match o with None -> res `Null | Some x -> new_m x);
          List.iter new_m l; res (`Int (List.length l))
        | [ `String "full_cart"; i ] ->
          let l = lift (fun p h e -> M.mvbdu_full_cartesian_decomposition p h e (mm i)) in
          List.iter new_m l; res (`Int (List.length l))
        | [ `String "full_cart_t"; t; i ] ->
          let l = lift (fun p h e -> M.mvbdu_full_cartesian_decomposition_with_threshold p h e ~threshold:(to_int t) (mm i)) in
          List.iter new_m l; res (`Int (List.length l))
        | [ `String "width"; i ] -> res (`Int (lift (fun p h e -> M.mvbdu_width p h e (mm i))))
        | [ `String "height"; i ] -> res (`Int (lift (fun p h e -> M.mvbdu_height p h e (mm i))))
        | [ `String "formula"; `Bool c; i ] ->
          res (`String (formula (lift (fun p h e -> M.mvbdu_to_formula ~cartesian_decomposition:c p h e (mm i)))))
        | [ `String "last_entry" ] -> res (`Int (lift (fun p h e -> M.last_entry p h e ())))
        | [ `String "save" ] -> push hs !handler; res `Null
        | [ `String "restore"; k ] -> handler := !hs.(to_int k); res `Null
        | _ -> failwith ("bad op " ^ Yojson.Basic.to_string op))
      ops;
    List.rev !results, !error, !handler
end

module P = Run (Mvbdu_wrapper.Mvbdu)
module O = Run (Mvbdu_wrapper.Optimized_Mvbdu)
module I = Ckappa_sig.Views_intbdu

(* Views_intbdu's keys and values are abstract ints (c_site_name, c_state) *)
let run_int parameters ops =
  let error = ref Exception.empty_exceptions_caught_and_uncaught in
  let e, h = Ckappa_sig.Views_bdu.reset parameters !error in
  let () = error := e in
  let () = I.import_handler h in
  let m = ref [||] and a = ref [||] and v = ref [||] and n = ref [||] in
  let push reg x = reg := Array.append !reg [| x |] in
  let results = ref [] in
  let res x = results := x :: !results in
  let new_m x = push m x; I.print parameters x; res (`String "m") in
  let new_a x = push a x; I.print_association_list parameters x; res (`Int (I.hash_of_association_list x)) in
  let new_v x = push v x; I.print_variables_list parameters x; res (`Int (I.hash_of_variables_list x)) in
  let () = new_m (I.mvbdu_false ()) in
  let () = new_m (I.mvbdu_true ()) in
  let new_n x = push n x; res (`String "n") in
  let mm i = !m.(to_int i) and aa i = !a.(to_int i) and vv i = !v.(to_int i) and nn i = !n.(to_int i) in
  List.iter
    (fun op ->
      match to_list op with
      | [ `String "true" ] -> new_m (I.mvbdu_true ())
      | [ `String "false" ] -> new_m (I.mvbdu_false ())
      | [ `String "not"; i ] -> new_m (I.mvbdu_not (mm i))
      | [ `String "id"; i ] -> new_m (I.mvbdu_id (mm i))
      | [ `String "unary_true"; i ] -> new_m (I.mvbdu_unary_true (mm i))
      | [ `String "unary_false"; i ] -> new_m (I.mvbdu_unary_false (mm i))
      | [ `String "and"; i; j ] -> new_m (I.mvbdu_and (mm i) (mm j))
      | [ `String "or"; i; j ] -> new_m (I.mvbdu_or (mm i) (mm j))
      | [ `String "xor"; i; j ] -> new_m (I.mvbdu_xor (mm i) (mm j))
      | [ `String "nand"; i; j ] -> new_m (I.mvbdu_nand (mm i) (mm j))
      | [ `String "nor"; i; j ] -> new_m (I.mvbdu_nor (mm i) (mm j))
      | [ `String "imply"; i; j ] -> new_m (I.mvbdu_imply (mm i) (mm j))
      | [ `String "rev_imply"; i; j ] -> new_m (I.mvbdu_rev_imply (mm i) (mm j))
      | [ `String "equiv"; i; j ] -> new_m (I.mvbdu_equiv (mm i) (mm j))
      | [ `String "nimply"; i; j ] -> new_m (I.mvbdu_nimply (mm i) (mm j))
      | [ `String "nrev_imply"; i; j ] -> new_m (I.mvbdu_nrev_imply (mm i) (mm j))
      | [ `String "bi_true"; i; j ] -> new_m (I.mvbdu_bi_true (mm i) (mm j))
      | [ `String "bi_false"; i; j ] -> new_m (I.mvbdu_bi_false (mm i) (mm j))
      | [ `String "fst"; i; j ] -> new_m (I.mvbdu_fst (mm i) (mm j))
      | [ `String "snd"; i; j ] -> new_m (I.mvbdu_snd (mm i) (mm j))
      | [ `String "nfst"; i; j ] -> new_m (I.mvbdu_nfst (mm i) (mm j))
      | [ `String "nsnd"; i; j ] -> new_m (I.mvbdu_nsnd (mm i) (mm j))
      | [ `String "equal"; i; j ] -> res (`Bool (I.equal (mm i) (mm j)))
      | [ `String "subseteq"; i; j ] -> res (`Bool (I.mvbdu_subseteq (mm i) (mm j)))
      | [ `String "redefine"; i; k ] -> new_m (I.mvbdu_redefine (mm i) (aa k))
      | [ `String "rename"; i; k ] -> new_m (I.mvbdu_rename (mm i) (nn k))
      | [ `String "keep"; i; k ] -> new_m (I.mvbdu_project_keep_only (mm i) (vv k))
      | [ `String "away"; i; k ] -> new_m (I.mvbdu_project_abstract_away (mm i) (vv k))
      | [ `String "of_asso"; k ] -> new_m (I.mvbdu_of_hconsed_asso (aa k))
      | [ `String "of_asso_list"; `Int kind; l ] ->
        let f = match kind with 0 -> I.mvbdu_of_association_list | 1 -> I.mvbdu_of_sorted_association_list | _ -> I.mvbdu_of_reverse_sorted_association_list in
        new_m (f (Obj.magic (pairs l)))
      | [ `String "of_range_list"; `Int kind; l ] ->
        let f = match kind with 0 -> I.mvbdu_of_range_list | 1 -> I.mvbdu_of_sorted_range_list | _ -> I.mvbdu_of_reverse_sorted_range_list in
        new_m (f (Obj.magic (ranges l)))
      | [ `String "build_asso"; `Int kind; l ] ->
        let f = match kind with 0 -> I.build_association_list | 1 -> I.build_sorted_association_list | _ -> I.build_reverse_sorted_association_list in
        new_a (f (Obj.magic (pairs l)))
      | [ `String "build_ren"; `Int kind; l ] ->
        let f = match kind with 0 -> I.build_renaming_list | 1 -> I.build_sorted_renaming_list | _ -> I.build_reverse_sorted_renaming_list in
        new_n (f (Obj.magic (pairs l)))
      | [ `String "build_vars"; `Int kind; l ] ->
        let f = match kind with 0 -> I.build_variables_list | 1 -> I.build_sorted_variables_list | _ -> I.build_reverse_sorted_variables_list in
        new_v (f (Obj.magic (ints l)))
      | [ `String "empty_asso" ] -> new_a (I.empty_association_list ())
      | [ `String "empty_ren" ] -> new_n (I.empty_renaming_list ())
      | [ `String "empty_vars" ] -> new_v (I.empty_variables_list ())
      | [ `String "overwrite"; i; j ] -> new_a (I.overwrite_association_lists (aa i) (aa j))
      | [ `String "merge"; i; j ] -> new_v (I.merge_variables_lists (vv i) (vv j))
      | [ `String "nbr"; i ] -> res (`Int (I.nbr_variables (vv i)))
      | [ `String "ext_vars"; i ] -> res (`List (List.map (fun x -> `Int (Obj.magic x)) (I.extensional_of_variables_list (vv i))))
      | [ `String "ext_asso"; i ] -> res (jpairs (Obj.magic (I.extensional_of_association_list (aa i))))
      | [ `String "ext_mvbdu"; i ] -> res (`List (List.map jpairs (Obj.magic (I.extensional_of_mvbdu (mm i)))))
      | [ `String "vars_of"; i ] -> new_v (I.variables_list_of_mvbdu (mm i))
      | [ `String "cart_abs"; i ] -> let l = I.mvbdu_cartesian_abstraction (mm i) in List.iter new_m l; res (`Int (List.length l))
      | [ `String "cart_dec"; i; k ] ->
        let o, l = I.mvbdu_cartesian_decomposition_depth (mm i) (to_int k) in
        (match o with None -> res `Null | Some x -> new_m x);
        List.iter new_m l; res (`Int (List.length l))
      | [ `String "full_cart"; i ] -> let l = I.mvbdu_full_cartesian_decomposition (mm i) in List.iter new_m l; res (`Int (List.length l))
      | [ `String "width"; i ] -> res (`Int (I.mvbdu_width (mm i)))
      | [ `String "height"; i ] -> res (`Int (I.mvbdu_height (mm i)))
      | [ `String "formula"; `Bool c; i ] -> res (`String (formula (Obj.magic (I.mvbdu_to_formula ~cartesian_decomposition:c (mm i)))))
      | _ -> failwith ("bad op " ^ Yojson.Basic.to_string op))
    ops;
  let e, h = I.export_handler !error in
  let () = error := e in
  let last =
    match h with
    | None -> `Null
    | Some h ->
      let e, _, n = Ckappa_sig.Views_bdu.last_entry parameters h !error () in
      error := e;
      `Int n
  in
  List.rev (last :: !results), !error

let parameters = lazy (Remanent_parameters.get_parameters ~called_from:Remanent_parameters_sig.KaSa ())

let mvbdu req =
  let parameters = Lazy.force parameters in
  let ops = to_list (member "ops" req) in
  let r, out =
    capture (fun () ->
        match member "mode" req with
        | `String "opt" -> let r, e, _ = O.run parameters ops in r, e
        | `String "int" -> run_int parameters ops
        | _ -> let r, e, _ = P.run parameters ops in r, e)
  in
  match r with
  | Ok (results, error) ->
    `Assoc [ "results", `List results; "out", `String out; "errors", Exception_without_parameter.to_json error ]
  | Error e -> `Assoc [ "out", `String out; "exn", `String (Printexc.to_string e) ]

let () =
  (* the first init of each instance (later requests reset) *)
  let parameters = Lazy.force parameters in
  let _ = capture (fun () ->
    let _ = Mvbdu_wrapper.Mvbdu.init parameters Exception.empty_exceptions_caught_and_uncaught in
    let _ = Mvbdu_wrapper.Optimized_Mvbdu.init parameters Exception.empty_exceptions_caught_and_uncaught in
    ()) in
  try
    while true do
      let line = input_line stdin in
      let answer =
        try
          let req = Yojson.Basic.from_string line in
          match member "cmd" req with
          | `String "mvbdu" -> mvbdu req
          | _ -> `Assoc [ "error", `String "unknown cmd" ]
        with e -> `Assoc [ "error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string answer);
      print_newline ()
    done
  with End_of_file -> ()
