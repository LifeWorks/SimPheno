(* Phase 8d oracle (fork S): core/symmetries (LKappa_auto, Affine_combinations,
   Patterns_extra, LKappa_group_action, Pattern_group_action, Symmetries,
   Symmetry_interface), on models compiled by Cli_init.get_compilation.

   One JSON request per line on stdin, one JSON answer per line on stdout:

   {"file": PATH, "syntax": "3"|"4", "rate": RATE, "trace": BOOL}

   RATE is a --rate-convention value (kasim, divide_by_nbr_of_autos_in_lhs,
   biochemist) or "common". The model is compiled as KaSa does for
   --compute-symmetries; then, in order (the caches are threaded through):
   1. per elementary rule: LKappa_auto.cannonic_form, nauto (four
      conventions), n_cc of its LKappa rule;
   2. per elementary rule: Affine_combinations.linearise of its rates
      (the terms printed and sorted: the map order is not part of the API);
   3. the species of the initial states (Symmetry_interface);
   4. Symmetries.detect_symmetries (with the trace when "trace") on a
      contact map built from the compilation's (agent ids order) and
      print_symmetries;
   5. for the detected and the maximal symmetries: representative of each
      species, equiv_class of each rule lhs pattern,
      equiv_class_of_a_species of each species;
   6. LKappa_group_action.saturate_domain_with_symmetric_patterns of the
      rule lhs patterns, finalized and printed.
   Answer: {"results": [...], "out": what was printed} (an exception
   stops the request and is the last result, "EXN ..."). *)

let capture f =
  let () = Format.pp_print_flush Format.std_formatter () in
  let () = Format.pp_print_flush Format.err_formatter () in
  let () = flush stdout and () = flush stderr in
  let tmp_out = Filename.temp_file "oracle_sym" ".out" in
  let fd_out = Unix.openfile tmp_out [ Unix.O_WRONLY; Unix.O_TRUNC ] 0o600 in
  let save_out = Unix.dup Unix.stdout in
  let save_err = Unix.dup Unix.stderr in
  let () = Unix.dup2 fd_out Unix.stdout in
  let () = Unix.dup2 fd_out Unix.stderr in
  let restore () =
    let () = Format.pp_print_flush Format.std_formatter () in
    let () = Format.pp_print_flush Format.err_formatter () in
    let () = flush stdout and () = flush stderr in
    let () = Unix.dup2 save_out Unix.stdout in
    let () = Unix.dup2 save_err Unix.stderr in
    List.iter Unix.close [ fd_out; save_out; save_err ]
  in
  let r = try Ok (f ()) with e -> Error e in
  let () = restore () in
  let ic = open_in_bin tmp_out in
  let s = really_input_string ic (in_channel_length ic) in
  close_in ic;
  Sys.remove tmp_out;
  r, s

open Yojson.Basic.Util

let results = ref []
let add s = results := `String s :: !results
let addf fmt = Format.kasprintf add fmt

let rate_of = function
  | "kasim" -> Remanent_parameters_sig.No_correction
  | "divide_by_nbr_of_autos_in_lhs" -> Remanent_parameters_sig.Divide_by_nbr_of_autos_in_lhs
  | "biochemist" -> Remanent_parameters_sig.Biochemist
  | _ -> Remanent_parameters_sig.Common

let pr_cc env f cc =
  Pattern.print_cc ~noCounters:false ~sigs:(Model.signatures env) ~with_id:false f cc

(* the contact map of the compilation as a Public_data.contact_map *)
let user_contact_map env (cm : Contact_map.t) =
  let sigs = Model.signatures env in
  [|
    Array.mapi
      (fun ag sites ->
        Some
          {
            User_graph.node_type = Format.asprintf "%a" (Signature.print_agent sigs) ag;
            User_graph.node_id = None;
            User_graph.node_sites =
              Array.mapi
                (fun s (states, links) ->
                  {
                    User_graph.site_name = Format.asprintf "%a" (Signature.print_site sigs ag) s;
                    User_graph.site_type =
                      User_graph.Port
                        {
                          User_graph.port_states =
                            Some
                              (List.map
                                 (fun i -> Format.asprintf "%a" (Signature.print_internal_state sigs ag s) i)
                                 (Mods.IntSet.elements states));
                          User_graph.port_links =
                            User_graph.LINKS (List.map (fun (a, b) -> (0, a), b) (Mods.Int2Set.elements links));
                        };
                  })
                sites;
          })
      cm;
  |]

(* the sites of each agent grouped by (states, links) (internal: states,
   binding: links, full: both), in site order; classes in order of their
   first site: a test input (Symmetries' own partition of the contact map
   is internal to the module) *)
let maximal_partition env (cm : Contact_map.t) =
  let group key sites =
    let l = Array.to_list (Array.mapi (fun i x -> i, x) sites) in
    let l = List.filter (fun (_, x) -> key x <> None) l in
    let rec aux = function
      | [] -> []
      | (i, x) :: t ->
        let same, others = List.partition (fun (_, y) -> key y = key x) t in
        (i :: List.map fst same) :: aux others
    in
    aux l
  in
  let nonempty f x = if f x = [] then None else Some (f x) in
  Array.map
    (fun sites ->
      {
        Symmetries_sig.over_internal_states = group (nonempty (fun (st, _) -> Mods.IntSet.elements st)) sites;
        Symmetries_sig.over_binding_states = group (nonempty (fun (_, l) -> Mods.Int2Set.elements l)) sites;
        Symmetries_sig.over_full_states =
          group
            (fun (st, l) ->
              if Mods.IntSet.is_empty st && Mods.Int2Set.is_empty l then None
              else Some (Mods.IntSet.elements st, Mods.Int2Set.elements l))
            sites;
      })
    (Array.sub cm 0 (Signature.size (Model.signatures env)))

let jid i = Yojson.Basic.to_string (Pattern.id_to_yojson i)

let print_aff aff =
  let l =
    Affine_combinations.AnonamisedExprMap.fold
      (fun k f acc ->
        Format.asprintf "%i/%i*%a" f.Fractions.num f.Fractions.den
          (Alg_expr.print
             (fun f m ->
               List.iter (fun a -> Array.iter (fun i -> Format.fprintf f "%s;" (Yojson.Basic.to_string (Pattern.id_to_yojson i))) a; Format.fprintf f "|") m)
             (fun f i -> Format.fprintf f "t%i" i)
             (fun f i -> Format.fprintf f "v%i" i))
          (fst k)
        :: acc)
      aff.Affine_combinations.linear []
  in
  String.concat " " (List.sort compare l)
  ^ Format.asprintf " + %i/%i" aff.Affine_combinations.affine.Fractions.num aff.Affine_combinations.affine.Fractions.den

let run file syntax rate trace =
  let cli = Run_cli_args.default in
  let () = cli.Run_cli_args.syntaxVersion <- (if syntax = "3" then Ast.V3 else Ast.V4) in
  let () = cli.Run_cli_args.inputKappaFileNames <- [ file ] in
  let c = Cli_init.get_compilation ~warning:(fun ~pos:_ _ -> ()) ~debug_mode:false cli in
  let env = c.Cli_init.env in
  let rules = Model.fold_rules (fun _ acc r -> r :: acc) [] env in
  (* 1 *)
  let cache = ref (LKappa_auto.init_cache ()) in
  let lift f = let c, x = f !cache in cache := c; x in
  let () =
    Model.fold_rules
      (fun i () r ->
        let lr = Model.get_ast_rule env r.Primitives.syntactic_rule in
        let h = lift (fun c -> LKappa_auto.cannonic_form c lr) in
        let n = List.map
            (fun rc -> try string_of_int (lift (fun c -> LKappa_auto.nauto rc c lr)) with e -> Printexc.to_string e)
            Remanent_parameters_sig.[ Common; No_correction; Divide_by_nbr_of_autos_in_lhs; Biochemist ]
        in
        let ncc = lift (fun c -> LKappa_auto.n_cc c lr) in
        addf "rule %i: hash %i nauto %s ncc %i" i (LKappa_auto.RuleCache.int_of_hashed_list h) (String.concat "," n) ncc)
      () env
  in
  (* 2 *)
  let () =
    Model.fold_rules
      (fun i () r ->
        addf "rate %i: %s" i (print_aff (Affine_combinations.linearise r.Primitives.rate));
        match r.Primitives.unary_rate with
        | None -> ()
        | Some (e, _) -> addf "unary rate %i: %s" i (print_aff (Affine_combinations.linearise e)))
      () env
  in
  (* 3 *)
  let preenv = Pattern.PreEnv.of_env (Model.domain env) in
  let _, species =
    Symmetry_interface.species_of_initial_state_env ~debug_mode:false env c.Cli_init.contact_map preenv
      c.Cli_init.init_l
  in
  let () = List.iter (fun s -> addf "species %a" (pr_cc env) s) species in
  (* 4 *)
  let () = Config.trace := trace in
  let () = Config.rate_convention := (if rate = "common" then "biochemist" else rate) in
  let parameters = Remanent_parameters.get_parameters ~called_from:Remanent_parameters_sig.KaSa () in
  let ucm = user_contact_map env c.Cli_init.contact_map in
  let sym =
    lift (fun c ->
        Symmetries.detect_symmetries ~parameters ~env c (rate_of rate) species rules ucm)
  in
  let () = Symmetries.print_symmetries ~parameters ~env sym in
  (* 5 *)
  let maximal = Array.map Symmetries_sig.clean (maximal_partition env c.Cli_init.contact_map) in
  let lhs = Model.fold_rules (fun _ acc r -> Array.fold_left (fun acc id -> id :: acc) acc r.Primitives.connected_components) [] env in
  let lhs = List.rev lhs in
  let () =
    List.iter
      (fun (name, red) ->
        let symc = ref (Symmetries.empty_cache ()) in
        let pre = ref (Pattern.PreEnv.of_env (Model.domain env)) in
        let seen = ref (Mods.DynArray.create 1 false) in
        List.iter
          (fun s ->
            let sc, rc, p, s' =
              Symmetries.representative ~parameters ~env !symc !cache !pre (Symmetries.Forward red) s
            in
            symc := sc; cache := rc; pre := p;
            addf "%s representative %a" name (pr_cc env) s')
          species;
        List.iter
          (fun id ->
            let sc, rc, p, a, (w, l) =
              Symmetries.equiv_class ~parameters ~env !seen !symc !cache !pre (Symmetries.Forward red) id
            in
            symc := sc; cache := rc; pre := p; seen := a;
            addf "%s equiv_class %s: %i [%s]" name (jid id) w
              (String.concat ";" (List.map (fun (i, k) -> Printf.sprintf "%s,%i" (jid i) k) l)))
          lhs;
        let seen2 = ref (Mods.DynArray.create 1 false) in
        List.iter
          (fun s ->
            let rc, p, a, l =
              Pattern_group_action.equiv_class_of_a_species ~parameters ~env
                ~partitions_internal_states:(fun i -> red.(i).Symmetries_sig.over_internal_states)
                ~partitions_binding_states:(fun i -> red.(i).Symmetries_sig.over_binding_states)
                ~partitions_full_states:(fun i -> red.(i).Symmetries_sig.over_full_states)
                !cache !pre !seen2 s
            in
            cache := rc; pre := p; seen2 := a;
            addf "%s species class: %s" name (String.concat " ; " (List.map (Format.asprintf "%a" (pr_cc env)) l)))
          species)
      [ "detected", sym.Symmetries.rules; "maximal", maximal ]
  in
  (* 6 *)
  let info = maximal, Mods.DynArray.create 1 false, ref (LKappa_auto.init_cache ()) in
  let ccs = Model.fold_rules (fun _ acc r -> r.Primitives.connected_components :: acc) [] env in
  let ccs = List.rev ccs in
  let pre = LKappa_group_action.saturate_domain_with_symmetric_patterns ~debug_mode:false ~compile_mode_on:false ~env info ccs
      (Pattern.PreEnv.of_env (Model.domain env)) in
  let domain, _ = Pattern.finalize ~debug_mode:false ~sharing:Pattern.No_sharing pre (Model.contact_map env) in
  addf "saturated %a" (Pattern.Env.print ~noCounters:false) domain

let () =
  try
    while true do
      let line = input_line stdin in
      let req = Yojson.Basic.from_string line in
      let file = req |> member "file" |> to_string in
      let syntax = req |> member "syntax" |> to_string in
      let rate = req |> member "rate" |> to_string in
      let trace = req |> member "trace" |> to_bool in
      let () = results := [] in
      let r, out = capture (fun () -> run file syntax rate trace) in
      let () = match r with Ok () -> () | Error e -> add ("EXN " ^ Printexc.to_string e) in
      let ans = `Assoc [ "results", `List (List.rev !results); "out", `String out ] in
      print_string (Yojson.Basic.to_string ans);
      print_newline ()
    done
  with End_of_file -> ()
