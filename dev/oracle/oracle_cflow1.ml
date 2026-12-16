(* Phase 7 oracle (agent cflow1): the lower layer of core/cflow.

   One JSON request per line on stdin, one JSON answer per line on stdout.
   Every request has "trace": FILE (the model, and the steps unless
   "steps": [STRING, ...] gives them, each a Trace.step_of_string text) and
   "dir": DIR (output directory of the KaSim-mode parameter, must exist).

   {"cmd":"handler"}  -> {"rules": [...], "agents": [...]}  (init_handler caches)
   {"cmd":"kfun", "funs": [F, ...]}  F in "split_init" "fill_siphon"
       "disambiguate" "clean_events" "po_cut" "pseudo_inverse"; applied in
       sequence (one handler) -> {"results": [{"steps": [JSON...], "n": N,
       "columns": [[PRED, [[EID, VALUE, MOD], ...]], ...]}, ...]} where
       "columns" is the handler's predicate map after the function
       (QPredicateMap.iter order); {"results": [...], "exn": TEXT} when F
       raises.
   {"cmd":"grid", "bool": B, "side": "none"|"own"}  -> build_grid of the
       steps paired with [] or their own side effects: {"flow": [[[N,S,Q],
       [[IMPACT, EID, KIND], ...]], ...], "pid_to_init": [[[N,S,Q], EID],...],
       "obs": [...], "init_tbl": [[EID, [...]], ...], "init_to_eidmax":
       [[K, V], ...]} (Hashtbl.iter orders), or
       {"exn": TEXT}. KIND: ["OBS", s] | ["RULE", i] | ["INIT", [..]] |
       ["PERT", s].
   {"cmd":"level"} -> {"levels": [[L, ...] per step], "obs": [[ids] per step]}:
       level_of_event for priority_opt in [None; weak; strong; causal] x
       parameter mode in [unset; Weak; Strong; Causal], with
       set = (fun id -> id mod 3 = 0); agent_id_in_obs of every step.
   {"cmd":"tick", "conf": [SIZE, CHAR], "calls": [[INIT, LAST, COUNTER, N], ...]}
       -> {"out": TEXT, "bars": [[...], ...]} or {"exn": ...}: tick_stories
       on a logger of Format.str_formatter. *)

module CI = Utilities.S.PH.B.PB.CI
module Po = CI.Po
module K = Po.K
module H = K.H

let field = Yojson.Basic.Util.member

let load req =
  let file = Yojson.Basic.Util.to_string (field "trace" req) in
  let dir = Yojson.Basic.Util.to_string (field "dir" req) in
  let () = Kappa_files.set_dir dir in
  let env, steps =
    Trace.fold_trace_file (fun _env steps step -> step :: steps) (fun _ -> []) file
  in
  let steps =
    match field "steps" req with
    | `List l ->
      List.map (fun j -> Trace.step_of_string (Yojson.Basic.Util.to_string j)) l
    | _ -> List.rev steps
  in
  env, steps

let parameter () =
  let p =
    H.build_parameter ~called_from:Remanent_parameters_sig.KaSim ~none:true
      ~weak:true ~strong:true ()
  in
  let p = H.set_log_step p true in
  let p = H.set_debugging_mode p false in
  let p = H.do_not_bound_itterations p in
  let p = H.use_bucket_sort p in
  p

let string_of_value = function
  | Predicate_maps.Internal_state_is s -> string_of_int s
  | Predicate_maps.Undefined -> "#Undef"
  | Predicate_maps.Present -> "#Here"
  | Predicate_maps.Free -> "#Free"
  | Predicate_maps.Bound_to (ag, n, s) ->
    Printf.sprintf "Bound_to %d %d %d" ag n s

let columns handler =
  let acc = ref [] in
  Predicate_maps.QPredicateMap.iter
    (fun p l ->
      acc :=
        `List
          [
            `String (Predicate_maps.string_of_predicate_info p);
            `List
              (List.map
                 (fun (e, v, b) -> `List [ `Int e; `String (string_of_value v); `Bool b ])
                 l);
          ]
        :: !acc)
    (H.get_predicate_map handler);
  `List (List.rev !acc)

let steps_json l = `List (List.map Trace.step_to_yojson l)

let kind_json = function
  | Causal.OBS s -> `List [ `String "OBS"; `String s ]
  | Causal.EVENT (Trace.RULE i) -> `List [ `String "RULE"; `Int i ]
  | Causal.EVENT (Trace.INIT l) ->
    `List [ `String "INIT"; `List (List.map (fun i -> `Int i) l) ]
  | Causal.EVENT (Trace.PERT s) -> `List [ `String "PERT"; `String s ]

let quark (n, s, q) = `List [ `Int n; `Int s; `Int q ]

let handle req =
  let env, steps = load req in
  let handler = H.init_handler env in
  match Yojson.Basic.Util.to_string (field "cmd" req) with
  | "handler" ->
    let n_rules = Model.nb_rules env in
    let n_agents = Signature.size (Model.signatures env) in
    `Assoc
      [
        "rules", `List (List.init n_rules (fun i -> `String (H.string_of_rule_id handler i)));
        "agents", `List (List.init n_agents (fun i -> `String (H.string_of_agent_id handler i)));
      ]
  | "kfun" ->
    let parameter = parameter () in
    let funs = Yojson.Basic.Util.to_list (field "funs" req) in
    let results = ref [] in
    let rec go steps = function
      | [] -> None
      | f :: q ->
        let r =
          try
            let steps', n =
              match Yojson.Basic.Util.to_string f with
              | "split_init" -> K.split_init steps, 0
              | "fill_siphon" -> K.fill_siphon steps, 0
              | "disambiguate" -> K.disambiguate steps, 0
              | "clean_events" -> K.clean_events steps, 0
              | "po_cut" ->
                let _, _, r =
                  Po.cut parameter handler (StoryProfiling.StoryStats.init_log_info ())
                    Exception.empty_exceptions_caught_and_uncaught steps
                in
                r
              | "pseudo_inverse" ->
                let _, _, r =
                  CI.cut parameter handler (StoryProfiling.StoryStats.init_log_info ())
                    Exception.empty_exceptions_caught_and_uncaught steps
                in
                r
              | s -> failwith ("unknown fun " ^ s)
            in
            Ok (steps', n)
          with e -> Error e
        in
        (match r with
        | Ok (steps', n) ->
          results :=
            `Assoc [ "steps", steps_json steps'; "n", `Int n; "columns", columns handler ]
            :: !results;
          go steps' q
        | Error e -> Some e)
    in
    (match go steps funs with
    | None -> `Assoc [ "results", `List (List.rev !results) ]
    | Some e ->
      `Assoc
        [ "results", `List (List.rev !results); "exn", `String (Printexc.to_string e) ])
  | "grid" ->
    let bool = Yojson.Basic.Util.to_bool (field "bool" req) in
    let own = Yojson.Basic.Util.to_string (field "side" req) = "own" in
    let list =
      List.map
        (fun s -> s, if own then Trace.side_effects_of_step s else [])
        steps
    in
    (try
       let grid = K.build_grid list bool handler in
       let tbl f t = let l = ref [] in Hashtbl.iter (fun k v -> l := f k v :: !l) t; `List (List.rev !l) in
       `Assoc
         [
           ( "flow",
             tbl
               (fun k att ->
                 `List
                   [
                     quark k;
                     `List
                       (List.map
                          (fun a ->
                            `List
                              [ `Int a.Causal.causal_impact; `Int a.Causal.eid; kind_json a.Causal.kind ])
                          att);
                   ])
               grid.Causal.flow );
           "pid_to_init", tbl (fun k v -> `List [ quark k; `Int v ]) grid.Causal.pid_to_init;
           "obs", `List (List.map (fun i -> `Int i) grid.Causal.obs);
           ( "init_tbl",
             tbl
               (fun k v ->
                 `List [ `Int k; `List (List.map (fun i -> `Int i) (Mods.IntSet.elements v)) ])
               grid.Causal.init_tbl );
           "init_to_eidmax", tbl (fun k v -> `List [ `Int k; `Int v ]) grid.Causal.init_to_eidmax;
         ]
     with e -> `Assoc [ "exn", `String (Printexc.to_string e) ])
  | "level" ->
    let parameter = parameter () in
    let params =
      [
        parameter;
        H.set_compression_weak parameter;
        H.set_compression_strong parameter;
        H.set_compression_none parameter;
      ]
    in
    let prios =
      [ None; Some Priority.weak; Some Priority.strong; Some Priority.causal ]
    in
    let set id = id mod 3 = 0 in
    let levels =
      List.map
        (fun s ->
          `List
            (List.concat_map
               (fun prio ->
                 List.map
                   (fun p ->
                     let _, _, l =
                       K.level_of_event prio p handler
                         (StoryProfiling.StoryStats.init_log_info ())
                         Exception.empty_exceptions_caught_and_uncaught s set
                     in
                     `String (Priority.string_of_level l))
                   params)
               prios))
        steps
    in
    let obs =
      List.map
        (fun s ->
          let _, _, set =
            K.agent_id_in_obs parameter handler
              (StoryProfiling.StoryStats.init_log_info ())
              Exception.empty_exceptions_caught_and_uncaught s
          in
          `List (List.map (fun i -> `Int i) (K.AgentIdSet.elements set)))
        steps
    in
    `Assoc [ "levels", `List levels; "obs", `List obs ]
  | "tick" ->
    let size, c =
      match field "conf" req with
      | `List [ `Int s; `String c ] -> s, c.[0]
      | _ -> failwith "bad conf"
    in
    let conf =
      { Configuration.empty with Configuration.progressSize = size; progressChar = c }
    in
    let logger = Loggers.open_logger_from_formatter Format.str_formatter in
    let bars = ref [] in
    let r =
      try
        List.iter
          (fun j ->
            match j with
            | `List [ `Bool i; `Int l; `Int c; `Int n ] ->
              let b, x, y, z =
                Tick_stories.tick_stories logger conf (fun _ -> ()) (i, l, c, n)
              in
              bars := `List [ `Bool b; `Int x; `Int y; `Int z ] :: !bars
            | _ -> failwith "bad call")
          (Yojson.Basic.Util.to_list (field "calls" req));
        None
      with e -> Some e
    in
    let () = Format.pp_print_flush Format.str_formatter () in
    let out = Format.flush_str_formatter () in
    `Assoc
      ([ "out", `String out; "bars", `List (List.rev !bars) ]
      @ match r with None -> [] | Some e -> [ "exn", `String (Printexc.to_string e) ])
  | _ -> `Assoc [ "error", `String "unknown cmd" ]

let () =
  try
    while true do
      let line = input_line stdin in
      let answer =
        try handle (Yojson.Basic.from_string line)
        with e -> `Assoc [ "error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string answer);
      print_newline ()
    done
  with End_of_file -> ()
