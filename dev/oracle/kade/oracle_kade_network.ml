(* Phase 9 oracle (fork O): KaDE's network generation (core/odes/odes.ml,
   compiled here without its .mli so that the network record is visible).

   oracle_kade_network.exe [KaDE options] FILES

   Runs KaDE.main (same command line, same messages, same errors and exit
   codes) up to Odes.network_from_compil, then, instead of exporting the
   ODEs, prints a dump of the network on stdout (after a line
   "=== network dump"):
   - get_data, n_rules, n_obs, fresh ids, max_stoch_coef, fictitious
     species, has_empty_lhs, has_time_reaction, the time-homogeneity flags;
   - the enriched rules (comment, rule id with mode, divide_rate_by, the
     rule, the lhs connected components);
   - the ode variables 1 .. fresh_ode_var_id - 1 with their species and
     number of automorphisms;
   - the reactions (reactants, products, tokens, rule id with mode, rule
     comment, count);
   - the variable declarations and the observables (expressions printed by
     Alg_expr.print: species sN, tokens tN, variables vN);
   - varmap, tokenmap.
   The Rust twin (rust/crates/kade-oracle, binary kade-network-oracle)
   prints the same; dev/oracle/kade_compare.py compares the two as two
   KaDE binaries (--ocaml / --rust). *)

module A = Odes.Make (Symmetry_interface)

let pr_arity f = function
  | Rule_modes.Usual -> Format.fprintf f "Usual"
  | Rule_modes.Unary -> Format.fprintf f "Unary"
  | Rule_modes.Unary_refinement -> Format.fprintf f "Unary_refinement"

let pr_dir f = function
  | Rule_modes.Direct -> Format.fprintf f "Direct"
  | Rule_modes.Op -> Format.fprintf f "Op"

let pr_mode f (id, ar, dir) = Format.fprintf f "(%i,%a,%a)" id pr_arity ar pr_dir dir

let pr_bool_opt f = function
  | None -> Format.fprintf f "None"
  | Some b -> Format.fprintf f "Some %b" b

let pr_int_opt f = function
  | None -> Format.fprintf f "None"
  | Some i -> Format.fprintf f "Some %i" i

let pr_ints f l =
  Format.fprintf f "[%s]" (String.concat ";" (List.map string_of_int l))

let pr_expr f e =
  Alg_expr.print
    (fun f i -> Format.fprintf f "s%i" i)
    (fun f i -> Format.fprintf f "t%i" i)
    (fun f i -> Format.fprintf f "v%i" i)
    f e

let dump compil (network : (A.ode_var_id, Ode_loggers_sig.ode_var_id) A.network) =
  let p fmt = Format.printf fmt in
  let nrules, nreactions, nspecies = A.get_data network in
  p "=== network dump@.";
  p "get_data: rules %i reactions %i species %i@." nrules nreactions nspecies;
  p "n_rules: %i n_obs: %i fresh_ode_var_id: %i fresh_var_id: %i@." network.A.n_rules network.A.n_obs
    network.A.fresh_ode_var_id network.A.fresh_var_id;
  p "max_stoch_coef: %i fictitious_species: %a has_empty_lhs: %a has_time_reaction: %a@."
    network.A.max_stoch_coef pr_int_opt network.A.fictitious_species pr_bool_opt network.A.has_empty_lhs
    pr_bool_opt network.A.has_time_reaction;
  p "time_homogeneous: obs %a vars %a rates %a@." pr_bool_opt network.A.time_homogeneous_obs pr_bool_opt
    network.A.time_homogeneous_vars pr_bool_opt network.A.time_homogeneous_rates;
  p "symmetries: %s@." (match network.A.symmetries with None -> "None" | Some _ -> "Some");
  p "--- rules (%i)@." (List.length network.A.rules);
  List.iter
    (fun (r : A.enriched_rule) ->
      p "rule %a divide_rate_by %i comment %S@." pr_mode r.A.rule_id_with_mode r.A.divide_rate_by r.A.comment;
      p "  %a@." (Symmetry_interface.print_rule ~compil) r.A.rule;
      List.iter
        (fun (id, cc) -> p "  cc %i: %a@." id (Symmetry_interface.print_connected_component ~compil) cc)
        r.A.lhs_cc)
    network.A.rules;
  p "--- ode variables@.";
  for i = 1 to network.A.fresh_ode_var_id - 1 do
    match Mods.DynArray.get network.A.ode_vars_tab i with
    | A.Nembed _ | A.Noccurrences _ as v ->
      let sp, nauto = Mods.DynArray.get network.A.species_tab i in
      p "%i %s nauto %i: %a@." i
        (match v with A.Nembed _ -> "Nembed" | _ -> "Noccurrences")
        nauto
        (Symmetry_interface.print_chemical_species ~compil)
        sp
    | A.Token t -> p "%i Token %i@." i t
    | A.Dummy -> p "%i Dummy@." i
  done;
  p "--- reactions (%i)@." (List.length network.A.reactions);
  List.iter
    (fun ((reactants, products, tokens, (r : A.enriched_rule)), n) ->
      p "%a -> %a tokens %a rule %a x%i %S@." pr_ints reactants pr_ints products pr_ints
        (List.map fst tokens) pr_mode r.A.rule_id_with_mode n r.A.comment)
    network.A.reactions;
  p "--- var declarations (%i)@." (List.length network.A.var_declaration);
  List.iter
    (function
      | A.Var (id, name, e) ->
        p "Var %i %s: %a@." id (match name with None -> "-" | Some s -> String.escaped s) pr_expr (fst e)
      | A.Init_expr (id, e, l) -> p "Init_expr %i %a: %a@." id pr_ints l pr_expr (fst e)
      | A.Dummy_decl -> p "Dummy_decl@.")
    network.A.var_declaration;
  p "--- obs (%i)@." (List.length network.A.obs);
  List.iter (fun (id, e) -> p "obs %i: %a@." id pr_expr (fst e)) network.A.obs;
  p "--- varmap@.";
  Mods.IntMap.iter (fun k v -> p "%i -> %i@." k v) network.A.varmap;
  p "--- tokenmap@.";
  Mods.IntMap.iter (fun k v -> p "%i -> %i@." k v) network.A.tokenmap;
  p "=== end@."

(* KaDE.main (core/odes/KaDE.ml) up to network_from_compil *)
let main ?(called_from = Remanent_parameters_sig.Server) () =
  let cli_args = Run_cli_args.default in
  let cli_args_gui = Run_cli_args.default_gui in
  let common_args = Common_args.default in
  let common_args_gui = Common_args.default_gui in
  let ode_args = Ode_args.default in
  let options =
    List.rev
      (Run_cli_args.options_gui cli_args_gui @ Ode_args.options ode_args @ Common_args.options_gui common_args_gui)
  in
  try
    let files = Ode_args.get_option options in
    let files = List.fold_left (fun list elt -> elt :: list) !(cli_args_gui.Run_cli_args.inputKappaFileNames_gui) files in
    let () =
      match files with
      | [] ->
        Format.printf "No input file has been provided.@.";
        exit 0
      | _ :: _ -> ()
    in
    let () = Common_args.copy_from_gui common_args_gui common_args in
    let () = Run_cli_args.copy_from_gui cli_args_gui cli_args in
    let () = cli_args.Run_cli_args.inputKappaFileNames <- files in
    let () = Kappa_files.set_dir cli_args.Run_cli_args.outputDirectory in
    let () = Parameter.debug_modeOn := common_args.Common_args.debug in
    let backend =
      match Tools.lowercase !(ode_args.Ode_args.backend) with
      | "octave" -> Loggers.Octave
      | "matlab" -> Loggers.Matlab
      | "mathematica" -> Loggers.Mathematica
      | "maple" -> Loggers.Maple
      | "dotnet" -> Loggers.DOTNET
      | "sbml" -> Loggers.SBML
      | s ->
        Format.printf "Wrong option %s.@.Only DOTNET, Matlab, Mathematica, Maple, Octave, and SBML backends are supported.@." s;
        exit 0
    in
    let rule_rate_convention =
      match Tools.lowercase !(ode_args.Ode_args.rule_rate_convention) with
      | "kasim" -> Remanent_parameters_sig.No_correction
      | "divide_by_nbr_of_autos_in_lhs" -> Remanent_parameters_sig.Divide_by_nbr_of_autos_in_lhs
      | "biochemist" -> Remanent_parameters_sig.Biochemist
      | s ->
        Format.printf "Wrong option %s.@.Only KaSim and Biochemist are supported.@." s;
        exit 0
    in
    let reaction_rate_convention =
      match backend, Tools.lowercase !(ode_args.Ode_args.reaction_rate_convention) with
      | ( (Loggers.Octave | Loggers.Matlab | Loggers.Mathematica | Loggers.Maple),
          ("kasim" | "divide_by_nbr_of_autos_in_lhs" | "biochemist") )
      | _, "kasim" ->
        Remanent_parameters_sig.No_correction
      | (Loggers.SBML | Loggers.DOTNET), "divide_by_nbr_of_autos_in_lhs" ->
        Remanent_parameters_sig.Divide_by_nbr_of_autos_in_lhs
      | (Loggers.SBML | Loggers.DOTNET), "biochemist" -> Remanent_parameters_sig.Biochemist
      | _, s ->
        Format.printf "Wrong option %s.@.Only KaSim and Biochemist are supported.@." s;
        exit 0
    in
    let max_size = !(ode_args.Ode_args.max_size_for_species) in
    let () = match !(ode_args.Ode_args.matlab_output) with None -> () | Some s -> Ode_loggers_sig.set_ode ~mode:Loggers.Matlab s in
    let () = match !(ode_args.Ode_args.octave_output) with None -> () | Some s -> Ode_loggers_sig.set_ode ~mode:Loggers.Octave s in
    let () = match !(ode_args.Ode_args.sbml_output) with None -> () | Some s -> Ode_loggers_sig.set_ode ~mode:Loggers.SBML s in
    let () = match !(ode_args.Ode_args.dotnet_output) with None -> () | Some s -> Ode_loggers_sig.set_ode ~mode:Loggers.DOTNET s in
    let count =
      match Tools.lowercase !(ode_args.Ode_args.count) with
      | "embedding" | "embeddings" -> Ode_args.Embeddings
      | "occurrences" | "occurrence" | "instances" | "instance" -> Ode_args.Occurrences
      | s ->
        Format.printf "Wrong option %s.@.Only Embeddings and Occurrences are supported.@." s;
        exit 0
    in
    let internal_meaning =
      match Tools.lowercase !(ode_args.Ode_args.internal_meaning) with
      | "embedding" | "embeddings" -> Ode_args.Embeddings
      | "occurrences" | "occurrence" | "instances" | "instance" -> Ode_args.Occurrences
      | s ->
        Format.printf "Wrong option %s.@.Only Embeddings and Occurrences are supported.@." s;
        exit 0
    in
    let show_reactions = !(ode_args.Ode_args.show_reactions) in
    let compute_jacobian = !(ode_args.Ode_args.compute_jacobian) in
    (* the oracle writes no ODE file: no check_not_exists *)
    let ignore_obs, dotnet =
      match backend with
      | Loggers.DOTNET -> true, true
      | Loggers.SBML | Loggers.Matrix | Loggers.HTML_Graph | Loggers.Js_Graph | Loggers.HTML | Loggers.HTML_Tabular
      | Loggers.DOT | Loggers.TXT | Loggers.TXT_Tabular | Loggers.GEPHI | Loggers.XLS ->
        true, false
      | Loggers.Octave | Loggers.Matlab | Loggers.Mathematica | Loggers.Maple | Loggers.Json -> false, false
    in
    let ast = A.get_ast cli_args in
    let preprocessed_ast = A.preprocess cli_args ast in
    let parameters = Ode_args.build_kasa_parameters ~called_from ode_args common_args in
    let parameters' = parameters in
    let ground, forward, backward = 0, 1, 2 in
    let reduction =
      match Tools.lowercase !(ode_args.Ode_args.with_symmetries) with
      | "none" | "ground" | "false" -> ground
      | "true" | "forward" -> forward
      | "backward" -> backward
      | _ -> ground
    in
    let network, compil =
      if (not (reduction = ground)) || !(ode_args.Ode_args.show_symmetries) then (
        let module B =
          (val Domain_selection.select_domain
                 ~reachability_parameters:(Remanent_parameters.get_reachability_analysis_parameters parameters)
                 ())
        in
        let export_to_kade = (module Export_to_KaDE.Export (B) : Export_to_KaDE.Type) in
        let module Export_to_kade = (val export_to_kade : Export_to_KaDE.Type) in
        let () = Format.printf "+ compute symmetric sites... @." in
        let state = Export_to_kade.init ~compil:(A.to_ast ast) () in
        let parameters = Export_to_kade.get_parameters state in
        let state = Export_to_kade.set_parameters parameters state in
        let _state, contact_map = Export_to_kade.get_contact_map ~accuracy_level:Public_data.High state in
        let parameters = Remanent_parameters.set_logger parameters (Remanent_parameters.get_logger parameters') in
        let parameters = Remanent_parameters.set_trace parameters (Remanent_parameters.get_trace parameters') in
        let compil =
          A.get_compil ~debug_mode:common_args.Common_args.debug ~dotnet ~reaction_rate_convention
            ~rule_rate_convention ~show_reactions ~count ~internal_meaning ~compute_jacobian cli_args
            preprocessed_ast
        in
        let network = A.init compil in
        let network = A.compute_symmetries_from_model parameters compil network contact_map in
        let network, compil =
          if reduction = backward then (
            let network = A.set_to_backward_symmetries_from_model network in
            let bwd_bisim = A.init_bwd_bisim_info network in
            let () =
              Format.printf "+ restart compilation to account for ~-equivalent patterns in algebraic expressions... @."
            in
            let compil =
              A.get_compil ~debug_mode:common_args.Common_args.debug ~dotnet ?bwd_bisim ~reaction_rate_convention
                ~rule_rate_convention ~show_reactions ~count ~internal_meaning ~compute_jacobian cli_args
                preprocessed_ast
            in
            let network = A.reset compil network in
            let network = A.set_to_backward_symmetries_from_model network in
            network, compil
          ) else if reduction = forward then
            A.set_to_forward_symmetries_from_model network, compil
          else
            network, compil
        in
        let () = if !(ode_args.Ode_args.show_symmetries) then A.print_symmetries parameters compil network in
        network, compil
      ) else (
        let compil =
          A.get_compil ~debug_mode:common_args.Common_args.debug ~dotnet ~reaction_rate_convention
            ~rule_rate_convention ~show_reactions ~count ~internal_meaning ~compute_jacobian cli_args
            preprocessed_ast
        in
        let network = A.init compil in
        network, compil
      )
    in
    let smash_reactions = !(ode_args.Ode_args.smash_reactions) in
    let network = A.network_from_compil ?max_size ~smash_reactions ~ignore_obs parameters compil network in
    dump compil network
  with
  | ExceptionDefn.Malformed_Decl er ->
    let () = Pp.error Format.pp_print_string er in
    exit 2
  | Sys_error msg ->
    let () = Format.eprintf "%s@." msg in
    exit 2

let () = main ~called_from:Remanent_parameters_sig.KaSa ()
