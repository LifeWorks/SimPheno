(* Phase 8c oracle (fork E): KaSa's main (core/KaSa_rep/main/KaSa.ml,
   copied, with Export.Export (A) in place of the Export_to_KaSa
   signature) followed by a dump, on stdout, of what the reachability
   analysis stored in the state that KaSa's own outputs do not all show:

   === reachability oracle ===
   ran: true|false                 (a reachability result is stored)
   dead rules / conditionally dead rules / dead agents / conditionally
   dead agents / separating transitions / transition system lengths /
   constraints (the internal constraints list, translated as
   Export.compute_constraints_list does)

   Usage: oracle_kasa_reachability.exe KASA-ARGS... (as KaSa). The Rust
   side is kappa-reachability/tests/oracle_reachability.rs, which prints the
   same dump after running the Rust KaSa (kasa::run_with_oracle_dump). *)

let rec string_of_formula = function
  | Logical_formulae.P s -> s
  | Logical_formulae.NOT f -> "!(" ^ string_of_formula f ^ ")"
  | Logical_formulae.AND (a, b) ->
    "(" ^ string_of_formula a ^ " & " ^ string_of_formula b ^ ")"
  | Logical_formulae.OR (a, b) ->
    "(" ^ string_of_formula a ^ " | " ^ string_of_formula b ^ ")"
  | Logical_formulae.IMPLY (a, b) ->
    "(" ^ string_of_formula a ^ " => " ^ string_of_formula b ^ ")"
  | Logical_formulae.True -> "T"
  | Logical_formulae.False -> "F"

let string_of_direction = function
  | Public_data.Direct_rule -> "direct"
  | Public_data.Reverse_rule -> "reverse"
  | Public_data.Both_directions -> "both"
  | Public_data.Dummy_rule_direction -> "dummy"
  | Public_data.Variable -> "variable"

let string_of_rule r =
  Printf.sprintf "%d|%s|%s|%s|%b|%s" r.Public_data.rule_id
    r.Public_data.rule_label r.Public_data.rule_ast
    (string_of_direction r.Public_data.rule_direction)
    r.Public_data.rule_hidden
    (Loc.to_string r.Public_data.rule_position)

let string_of_agent_kind a =
  Printf.sprintf "%d|%s|%s" a.Public_data.agent_id a.Public_data.agent_ast
    (String.concat ";" (List.map Loc.to_string a.Public_data.agent_position))

let string_of_opt f = function None -> "-" | Some x -> f x

let string_of_binding = function
  | Site_graphs.KaSa_site_graph.Free -> "free"
  | Site_graphs.KaSa_site_graph.Wildcard -> "?"
  | Site_graphs.KaSa_site_graph.Bound_to_unknown -> "_"
  | Site_graphs.KaSa_site_graph.Binding_type (a, s) -> a ^ "." ^ s
  | Site_graphs.KaSa_site_graph.Bound_to i ->
    string_of_int (Site_graphs.KaSa_site_graph.int_of_bond_index i)

let string_of_site_graph l =
  String.concat ","
    (List.map
       (fun (name, interface) ->
         name ^ "("
         ^ String.concat " "
             (List.rev
                (Wrapped_modules.LoggedStringMap.fold
                   (fun site (int, bind, counter) acc ->
                     Printf.sprintf "%s{%s}[%s]{%s}" site
                       (string_of_opt (fun x -> x) int)
                       (string_of_opt string_of_binding bind)
                       (string_of_opt
                          (fun (a, b) ->
                            string_of_opt string_of_int a ^ ".."
                            ^ string_of_opt string_of_int b)
                          counter)
                     :: acc)
                   interface []))
         ^ ")")
       l)

let dump_oracle state =
  let p fmt = Printf.printf fmt in
  let () = Format.pp_print_flush Format.std_formatter () in
  let () = flush stdout in
  p "=== reachability oracle ===\n";
  p "ran: %b\n" (Remanent_state.get_reachability_result state <> None);
  let opt name f = function
    | None -> p "%s: none\n" name
    | Some l ->
      p "%s: %d\n" name (List.length l);
      List.iter (fun x -> p "  %s\n" (f x)) l
  in
  opt "dead rules" string_of_rule (Remanent_state.get_dead_rules state);
  opt "conditionally dead rules"
    (fun (r, f) -> string_of_rule r ^ " if " ^ string_of_formula f)
    (Remanent_state.get_conditionally_dead_rules state);
  opt "dead agents" string_of_agent_kind (Remanent_state.get_dead_agents state);
  opt "conditionally dead agents"
    (fun (a, f) -> string_of_agent_kind a ^ " if " ^ string_of_formula f)
    (Remanent_state.get_conditionally_dead_agents state);
  opt "separating transitions"
    (fun (r, l) ->
      string_of_rule r ^ " : "
      ^ String.concat ";" (List.map (fun (a, b) -> a ^ "->" ^ b) l))
    (Remanent_state.get_separating_transitions state);
  opt "transition system lengths" string_of_int
    (Remanent_state.get_transition_system_length state);
  opt "constraints"
    (fun (domain, lemmas) ->
      domain ^ " ("
      ^ string_of_int (List.length lemmas)
      ^ ")"
      ^ String.concat ""
          (List.map
             (fun lem ->
               let hyp = Public_data.get_hyp lem in
               let refine = Public_data.get_refinement lem in
               let _, hyp =
                 Ckappa_site_graph.site_graph_to_list
                   Exception.empty_exceptions_caught_and_uncaught
                   (Site_graphs.KaSa_site_graph.get_string_version hyp)
               in
               let _, refine =
                 Ckappa_site_graph.site_graph_list_to_list
                   Exception.empty_exceptions_caught_and_uncaught refine
               in
               "\n    " ^ string_of_site_graph hyp ^ " =>"
               ^ String.concat " v"
                   (List.map
                      (fun (g, f) ->
                        " [" ^ string_of_site_graph g ^ "]"
                        ^ string_of_opt string_of_formula f)
                      refine))
             lemmas))
    (Remanent_state.get_internal_constraints_list state);
  flush stdout

let main () =
  let start_time = Sys.time () in
  let errors = Exception.empty_exceptions_caught_and_uncaught in
  let _, parameters, _ = Get_option.get_option errors in
  let module A =
    (val Domain_selection.select_domain
           ~reachability_parameters:
             (Remanent_parameters.get_reachability_analysis_parameters
                parameters)
           ())
  in
  let module Export_to_KaSa = struct
    include Export.Export (A)

    let init () = init ~called_from:Remanent_parameters_sig.KaSa ()
    let get_scc_decomposition = get_internal_scc_decomposition
    let get_constraints_list = get_internal_constraints_list
    let output_influence_map = output_internal_influence_map
    let output_constraints_list = output_internal_constraints_list
    let output_scc_decomposition = dump_internal_scc_decomposition
    let get_influence_map = get_internal_influence_map
  end in
  let state = Export_to_KaSa.init () in
  let state =
    if Remanent_parameters.get_compute_symmetries parameters then
      fst (Export_to_KaSa.get_env state)
    else
      state
  in
  let parameters = Export_to_KaSa.get_parameters state in
  (*-----------------------------------------------------------------------*)
  (*WORK IN PROCESS:*)
  let state =
    if Remanent_parameters.get_do_scc parameters then (
      let accuracy_level_cm =
        match Remanent_parameters.get_contact_map_accuracy_level parameters with
        | Remanent_parameters_sig.None -> Public_data.Low
        | Remanent_parameters_sig.Low -> Public_data.Low
        | Remanent_parameters_sig.Medium | Remanent_parameters_sig.High
        | Remanent_parameters_sig.Full ->
          Public_data.Full
      in
      let accuracy_level_scc =
        match Remanent_parameters.get_scc_accuracy_level parameters with
        | Remanent_parameters_sig.None | Remanent_parameters_sig.Low ->
          Public_data.Low
        | Remanent_parameters_sig.Medium | Remanent_parameters_sig.High
        | Remanent_parameters_sig.Full ->
          Public_data.High
      in
      let state =
        Export_to_KaSa.output_scc_decomposition ~accuracy_level_cm
          ~accuracy_level_scc state
      in
      state
    ) else
      state
  in
  (*--------------------------------------------------------------------*)
  let state =
    let bool, state =
      if Remanent_parameters.get_do_contact_map parameters then (
        match Remanent_parameters.get_contact_map_accuracy_level parameters with
        | Remanent_parameters_sig.None | Remanent_parameters_sig.Low ->
          ( true,
            Export_to_KaSa.output_internal_contact_map
              ~accuracy_level:Public_data.Low state )
        | Remanent_parameters_sig.Medium | Remanent_parameters_sig.High
        | Remanent_parameters_sig.Full ->
          false, state
      ) else
        false, state
    in
    if bool then
      state
    else if Remanent_parameters.get_trace parameters || Print_cckappa.trace then (
      let state, c_compil = Export_to_KaSa.get_c_compilation state in
      let parameters' =
        Remanent_parameters.update_prefix parameters "Compilation:"
      in
      let state = Export_to_KaSa.set_parameters parameters' state in
      let state = Export_to_KaSa.dump_c_compil state c_compil in
      let state = Export_to_KaSa.set_parameters parameters state in
      state
    ) else
      state
  in
  let error = Export_to_KaSa.get_errors state in
  let state = Export_to_KaSa.set_errors error state in

  (*-----------------------------------------------------------------------*)
  let state =
    if Remanent_parameters.get_do_influence_map parameters then (
      let state =
        Export_to_KaSa.output_influence_map
          ~accuracy_level:
            (match
               Remanent_parameters.get_influence_map_accuracy_level parameters
             with
            | Remanent_parameters_sig.None | Remanent_parameters_sig.Low ->
              Public_data.Low
            | Remanent_parameters_sig.Medium -> Public_data.Medium
            | Remanent_parameters_sig.High | Remanent_parameters_sig.Full ->
              Public_data.High)
          state
      in
      state
    ) else
      state
  in
  (*-----------------------------------------------------------------------*)
  let state =
    if
      Remanent_parameters.get_do_reachability_analysis parameters
      || Remanent_parameters.get_compute_separating_transitions parameters
    then
      if Remanent_parameters.get_trace parameters then
        Export_to_KaSa.output_constraints_list state
      else
        fst (Export_to_KaSa.get_reachability_analysis state)
    else
      state
  in
  let state =
    if Remanent_parameters.get_do_contact_map parameters then (
      match Remanent_parameters.get_contact_map_accuracy_level parameters with
      | Remanent_parameters_sig.Medium | Remanent_parameters_sig.High
      | Remanent_parameters_sig.Full ->
        Export_to_KaSa.output_internal_contact_map
          ~accuracy_level:Public_data.Medium state
      | Remanent_parameters_sig.None | Remanent_parameters_sig.Low -> state
    ) else
      state
  in
  let state =
    if Remanent_parameters.get_compute_symmetries parameters then (
      match Remanent_parameters.get_contact_map_accuracy_level parameters with
      | Remanent_parameters_sig.Medium | Remanent_parameters_sig.High
      | Remanent_parameters_sig.Full ->
        Export_to_KaSa.output_symmetries ~accuracy_level:Public_data.Medium
          state
      | Remanent_parameters_sig.None | Remanent_parameters_sig.Low ->
        Export_to_KaSa.output_symmetries ~accuracy_level:Public_data.Low state
    ) else
      state
  in
  (*-----------------------------------------------------------------------*)
  (*Stochastic flow of information*)
  let state, _stochastic_flow_opt =
    if Remanent_parameters.get_do_stochastic_flow_of_information parameters then (
      let state, output = Export_to_KaSa.get_ctmc_flow state in
      state, Some output
    ) else
      state, None
  in
  let state, _ode_flow_opt =
    if Remanent_parameters.get_do_ODE_flow_of_information parameters then (
      let state, output = Export_to_KaSa.get_ode_flow state in
      state, Some output
    ) else
      state, None
  in
  let _ = Exception.print parameters (Export_to_KaSa.get_errors state) in
  let () =
    if Remanent_parameters.get_print_efficiency parameters then (
      let end_time = Sys.time () in
      let cpu_time = end_time -. start_time in
      let handler, dead_rules, separating_transitions, transition_system_length
          =
        Export_to_KaSa.get_data state
      in
      let () =
        Loggers.fprintf
          (Remanent_parameters.get_logger parameters)
          "CPU time: %g s." cpu_time
      in
      let () =
        match handler with
        | None -> ()
        | Some l ->
          Loggers.fprintf
            (Remanent_parameters.get_logger parameters)
            "; rules: %i" l.Cckappa_sig.nrules
      in
      let () =
        match dead_rules with
        | None -> ()
        | Some l ->
          Loggers.fprintf
            (Remanent_parameters.get_logger parameters)
            "; dead rules: %i" (List.length l)
      in
      let () =
        match separating_transitions with
        | None -> ()
        | Some l ->
          let json = Public_data.separating_transitions_to_json l in
          let l = Public_data.separating_transitions_of_json json in
          let nr, nt =
            List.fold_left
              (fun (nr, nt) (_, l) -> nr + 1, nt + List.length l)
              (0, 0) l
          in
          Loggers.fprintf
            (Remanent_parameters.get_logger parameters)
            "; separating transitions: %i in %i rules ;" nt nr
      in
      let () =
        Loggers.print_newline (Remanent_parameters.get_logger parameters)
      in
      let _ =
        match transition_system_length with
        | None -> ()
        | Some l ->
          let () =
            Loggers.fprintf
              (Remanent_parameters.get_logger parameters)
              "transition system lengths: %a"
              (fun fmt -> List.iter (Format.fprintf fmt "%i;"))
              l
          in
          let () =
            Loggers.print_newline (Remanent_parameters.get_logger parameters)
          in
          let sum, nbr, longest =
            List.fold_left
              (fun (sum, nbr, longest) i -> sum + i, succ nbr, max longest i)
              (0, 0, 0) l
          in
          let () =
            Loggers.fprintf
              (Remanent_parameters.get_logger parameters)
              "Total: %i; Average: %i; Longest: %i" sum
              (int_of_float (ceil (float_of_int sum /. float_of_int nbr)))
              longest
          in
          let () =
            Loggers.print_newline (Remanent_parameters.get_logger parameters)
          in
          ()
      in
      let () =
        Loggers.fprintf (Remanent_parameters.get_logger parameters) "."
      in
      let () =
        Loggers.print_newline (Remanent_parameters.get_logger parameters)
      in
      ()
    )
  in
  let () =
    if
      Remanent_parameters.get_backdoor_nbr_of_scc parameters
      || Remanent_parameters.get_backdoor_average_size_of_scc parameters
      || Remanent_parameters.get_backdoor_nbr_of_dead_rules parameters
      || Remanent_parameters
         .get_backdoor_nbr_of_non_weakly_reversible_transitions parameters
      || Remanent_parameters.get_backdoor_timing parameters
      || Remanent_parameters
         .get_backdoor_nbr_of_rules_with_non_weakly_reversible_transitions
           parameters
      || Remanent_parameters.get_backdoor_nbr_of_rules parameters
      || Remanent_parameters.get_backdoor_nbr_of_constraints parameters
      || Remanent_parameters.get_backdoor_nbr_of_nr_constraints parameters
      || Remanent_parameters.get_backdoor_nbr_of_influences parameters
    then (
      let handler, dead_rules, separating_transitions, _ =
        Export_to_KaSa.get_data state
      in
      let () =
        if Remanent_parameters.get_backdoor_nbr_of_dead_rules parameters then (
          let () =
            match dead_rules with
            | None -> ()
            | Some dead_rules ->
              Loggers.fprintf
                (Remanent_parameters.get_logger_backdoor parameters)
                "%i" (List.length dead_rules)
          in
          ()
        )
      in
      let () =
        if Remanent_parameters.get_backdoor_nbr_of_rules parameters then (
          let () =
            match handler with
            | None -> ()
            | Some l ->
              Loggers.fprintf
                (Remanent_parameters.get_logger_backdoor parameters)
                "%i" l.Cckappa_sig.nrules
          in
          ()
        )
      in
      let () =
        if
          Remanent_parameters
          .get_backdoor_nbr_of_non_weakly_reversible_transitions parameters
        then (
          let () =
            match separating_transitions with
            | None -> ()
            | Some l ->
              let nt =
                List.fold_left (fun nt (_, l) -> nt + List.length l) 0 l
              in
              Loggers.fprintf
                (Remanent_parameters.get_logger_backdoor parameters)
                "%i" nt
          in
          ()
        )
      in
      let () =
        if
          Remanent_parameters
          .get_backdoor_nbr_of_rules_with_non_weakly_reversible_transitions
            parameters
        then (
          let () =
            match separating_transitions with
            | None -> ()
            | Some l ->
              let nt = List.length l in
              Loggers.fprintf
                (Remanent_parameters.get_logger_backdoor parameters)
                "%i" nt
          in
          ()
        )
      in
      let () =
        if Remanent_parameters.get_backdoor_nbr_of_constraints parameters then (
          let _, constraints = Export_to_KaSa.get_constraints_list state in
          let n_constraints =
            List.fold_left (fun n (_, l) -> n + List.length l) 0 constraints
          in
          Loggers.fprintf
            (Remanent_parameters.get_logger_backdoor parameters)
            "%i" n_constraints
        )
      in
      let () =
        if Remanent_parameters.get_backdoor_nbr_of_nr_constraints parameters
        then (
          let _, constraints = Export_to_KaSa.get_constraints_list state in
          let n_constraints =
            List.fold_left
              (fun n (x, l) ->
                if x <> "Views domain - non relational properties" then
                  n + List.length l
                else
                  n)
              0 constraints
          in
          Loggers.fprintf
            (Remanent_parameters.get_logger_backdoor parameters)
            "%i" n_constraints
        )
      in
      let () =
        if Remanent_parameters.get_backdoor_nbr_of_influences parameters then (
          let _, (_, influence_plus, influence_minus) =
            Export_to_KaSa.get_influence_map
              ~accuracy_level:
                (match
                   Remanent_parameters.get_influence_map_accuracy_level
                     parameters
                 with
                | Remanent_parameters_sig.None | Remanent_parameters_sig.Low ->
                  Public_data.Low
                | Remanent_parameters_sig.Medium -> Public_data.Medium
                | Remanent_parameters_sig.High | Remanent_parameters_sig.Full ->
                  Public_data.High)
              state
          in
          let n_constraints =
            Ckappa_sig.PairRule_setmap.Map.fold
              (fun _ _ n -> 1 + n)
              influence_plus
              (Ckappa_sig.PairRule_setmap.Map.fold
                 (fun _ _ n -> 1 + n)
                 influence_minus 0)
          in
          Loggers.fprintf
            (Remanent_parameters.get_logger_backdoor parameters)
            "%i" n_constraints
        )
      in
      let () =
        if Remanent_parameters.get_backdoor_nbr_of_scc parameters then (
          let accuracy_level_cm =
            match
              Remanent_parameters.get_contact_map_accuracy_level parameters
            with
            | Remanent_parameters_sig.None -> Public_data.Low
            | Remanent_parameters_sig.Low -> Public_data.Low
            | Remanent_parameters_sig.Medium | Remanent_parameters_sig.High
            | Remanent_parameters_sig.Full ->
              Public_data.Full
          in
          let accuracy_level_scc =
            match Remanent_parameters.get_scc_accuracy_level parameters with
            | Remanent_parameters_sig.None | Remanent_parameters_sig.Low ->
              Public_data.Low
            | Remanent_parameters_sig.Medium | Remanent_parameters_sig.High
            | Remanent_parameters_sig.Full ->
              Public_data.High
          in
          let _, scc =
            Export_to_KaSa.get_scc_decomposition ~accuracy_level_cm
              ~accuracy_level_scc state
          in
          let n_constraints = List.length scc in
          Loggers.fprintf
            (Remanent_parameters.get_logger_backdoor parameters)
            "%i" n_constraints
        )
      in
      let () =
        if Remanent_parameters.get_backdoor_average_size_of_scc parameters then (
          let accuracy_level_cm =
            match
              Remanent_parameters.get_contact_map_accuracy_level parameters
            with
            | Remanent_parameters_sig.None -> Public_data.Low
            | Remanent_parameters_sig.Low -> Public_data.Low
            | Remanent_parameters_sig.Medium | Remanent_parameters_sig.High
            | Remanent_parameters_sig.Full ->
              Public_data.Full
          in
          let accuracy_level_scc =
            match Remanent_parameters.get_scc_accuracy_level parameters with
            | Remanent_parameters_sig.None | Remanent_parameters_sig.Low ->
              Public_data.Low
            | Remanent_parameters_sig.Medium | Remanent_parameters_sig.High
            | Remanent_parameters_sig.Full ->
              Public_data.High
          in
          let _, scc =
            Export_to_KaSa.get_scc_decomposition ~accuracy_level_cm
              ~accuracy_level_scc state
          in
          let n_scc = List.length scc in
          if n_scc > 0 then (
            let n_constraints =
              List.fold_left (fun n l -> n + List.length l) 0 scc
            in
            let n_constraints = n_constraints / n_scc in
            Loggers.fprintf
              (Remanent_parameters.get_logger_backdoor parameters)
              "%i" n_constraints
          ) else
            Loggers.fprintf
              (Remanent_parameters.get_logger_backdoor parameters)
              "N/A"
        )
      in
      let () =
        if Remanent_parameters.get_backdoor_timing parameters then (
          let end_time = Sys.time () in
          let cpu_time = end_time -. start_time in
          let () =
            if cpu_time <= 1. then
              Loggers.fprintf
                (Remanent_parameters.get_logger_backdoor parameters)
                "%0.3f" cpu_time
            else if cpu_time <= 10. then
              Loggers.fprintf
                (Remanent_parameters.get_logger_backdoor parameters)
                "%.2f" cpu_time
            else if cpu_time <= 1000. then
              Loggers.fprintf
                (Remanent_parameters.get_logger_backdoor parameters)
                "%3.0f" cpu_time
            else
              Loggers.fprintf
                (Remanent_parameters.get_logger_backdoor parameters)
                "%3.0g" cpu_time
          in
          ()
        )
      in
      let () =
        Loggers.flush_logger
          (Remanent_parameters.get_logger_backdoor parameters)
      in
      ()
    )
  in
  dump_oracle state
let () = main ()
