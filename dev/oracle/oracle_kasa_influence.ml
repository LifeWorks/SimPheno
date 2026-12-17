(* Phase 8b oracle: quarks, the influence map (Low and Medium accuracy,
   bidirectional and local views, DOT / HTML / DIM output) and the flow
   of information (ODE and CTMC semantics) of KaSa (docs/rust-rewrite/PLAN.md,
   Phase 8b).

   One JSON request per line on stdin, one JSON answer per line on stdout.

   {"cmd":"influence", "files": [FILE, ...], "syntax": "4"|"3", "dir": DIR,
    "trace": BOOL (default false), "im_format": "DOT"|"HTML"|"DIM"
    (default "DOT"), "full_def": BOOL (default false: the
    --prompt-full-{rule,var}-def flags), "local": [[NODE, FWD, BWD, TOTAL],
    ...] (FWD/BWD: an int or null; default [])}

   sets the Config references KaSa reads (output directories = DIR, which
   must exist; do_ODE_flow_of_information and
   do_stochastic_flow_of_information on), makes the KaSa parameters with
   the deterministic header fields of oracle_kasa_frontend.ml and runs:
     "frontend"  parse, Prepreprocess.translate_compil,
                 List_tokens.scan_compil, Preprocess.translate_c_compil
                 (as export.ml: prefixes "Signature:" / "Compilation:"; no
                 dumps, they are oracle_kasa_frontend's)
     "quarks"    Quark.quarkify, Print_quarks.print_quarks (prefix
                 "Quarks:", as Export.get_quark_map)
     "low"       Influence_map.compute_influence_map, then
                 Print_quarks.print_wake_up_map / print_inhibition_map
                 (Handler txt printers, prefix "Influence_map:"), then
                 Print_quarks.dot_of_influence_map ~logger on DIR/low.EXT
                 (a logger in the im_format mode on a fresh channel, closed
                 with Loggers.close_logger after, as KaSa's
                 open_influence_map_file path does)
     "medium"    Algebraic_construction.filter_influence on both maps (true /
                 false), the two text dumps, dot_of_influence_map on
                 DIR/medium.EXT
     "bidirectional"  Bidirectional_influence_map.convert of the Medium map
                 and Bidirectional_influence_map.dump
     "local"     Local_influence_map.init_blackboard, then for each
                 [NODE, FWD, BWD, TOTAL] explore_influence_map (one
                 blackboard threaded through) and dot_of_influence_map on
                 DIR/local_K.EXT
     "ode_flow"  Ode_fragmentation.scan_rule_set
     "ctmc_flow" Stochastic_classes.stochastic_classes
   Answer as oracle_kasa_frontend: {"stages": [{"stage", "out", "err"}...],
   "files": {NAME: CONTENT} (DIR but profiling.html), "errors": ...} or
   "exn" when a stage raises. *)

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

let read_file f =
  let ic = open_in_bin f in
  let s = really_input_string ic (in_channel_length ic) in
  close_in ic;
  s

exception Stage_failed of exn

let influence req =
  let field = Yojson.Basic.Util.member in
  let to_bool_d d j = match j with `Bool b -> b | _ -> d in
  let files =
    List.map Yojson.Basic.Util.to_string
      (Yojson.Basic.Util.to_list (field "files" req))
  in
  let dir = Yojson.Basic.Util.to_string (field "dir" req) in
  let syntax = match field "syntax" req with `String s -> s | _ -> "4" in
  let im_format =
    match field "im_format" req with `String s -> s | _ -> "DOT"
  in
  let full_def = to_bool_d false (field "full_def" req) in
  let locals =
    match field "local" req with
    | `List l ->
      List.map
        (fun x ->
          match x with
          | `List [ `Int n; f; b; `Int t ] ->
            let o = function `Int i -> Some i | _ -> None in
            n, o f, o b, t
          | _ -> failwith "bad local request")
        l
    | _ -> []
  in
  let () = Config.syntax_version := syntax in
  let () = Config.trace := to_bool_d false (field "trace" req) in
  let () = Config.influence_map_format := im_format in
  let () = Config.prompt_full_var_def := full_def in
  let () = Config.prompt_full_rule_def := full_def in
  let () = Config.do_ODE_flow_of_information := true in
  let () = Config.do_stochastic_flow_of_information := true in
  let () = Config.influence_map_file := "influence" in
  let () = Config.output_directory := dir in
  let () = Config.output_cm_directory := dir in
  let () = Config.output_im_directory := dir in
  let parameters =
    Remanent_parameters.get_parameters ~called_from:Remanent_parameters_sig.KaSa
      ()
  in
  let m = parameters.Remanent_parameters_sig.marshalisable_parameters in
  let parameters =
    {
      parameters with
      Remanent_parameters_sig.marshalisable_parameters =
        {
          m with
          Remanent_parameters_sig.command_line = [| "KaSa"; "oracle" |];
          Remanent_parameters_sig.launching_date = Unix.gmtime 0.;
          Remanent_parameters_sig.time_shift = 0;
          Remanent_parameters_sig.hostname = "host";
          Remanent_parameters_sig.version = "VERSION";
          Remanent_parameters_sig.tk_interface = false;
        };
    }
  in
  let syntax_version = Remanent_parameters.get_syntax_version parameters in
  let error = ref Exception.empty_exceptions_caught_and_uncaught in
  let results = ref [] in
  let run name f =
    let r, out, err = capture f in
    results :=
      `Assoc [ "stage", `String name; "out", `String out; "err", `String err ]
      :: !results;
    match r with Ok x -> x | Error e -> raise (Stage_failed e)
  in
  let with_prefix p = Remanent_parameters.update_prefix parameters p in
  let ext, mode =
    match im_format with
    | "HTML" -> ".html", Loggers.HTML_Graph
    | "DIM" -> ".dim.json", Loggers.Matrix
    | _ -> ".dot", Loggers.DOT
  in
  let dot handler c_compil name im =
    let ch = open_out (Filename.concat dir (name ^ ext)) in
    let logger = Loggers.open_logger_from_channel ~mode ch in
    let e =
      Print_quarks.dot_of_influence_map ~logger parameters !error handler
        c_compil im
    in
    let () = Loggers.close_logger logger in
    let () = close_out ch in
    error := e
  in
  let txt_maps p handler c_compil wake inhib =
    let e =
      Print_quarks.print_wake_up_map p !error handler c_compil
        Handler.print_rule_txt Handler.print_var_txt
        Handler.get_label_of_rule_txt Handler.get_label_of_var_txt
        Handler.print_labels "\n" wake
    in
    let e =
      Print_quarks.print_inhibition_map p e handler c_compil
        Handler.print_rule_txt Handler.print_var_txt
        Handler.get_label_of_rule_txt Handler.get_label_of_var_txt
        Handler.print_labels "\n" inhib
    in
    error := e
  in
  let outcome =
    try
      let handler, c_compil =
        run "frontend" (fun () ->
            let compil =
              Cli_init.get_ast_from_list_of_files syntax_version files
            in
            let e, refined =
              Prepreprocess.translate_compil parameters !error compil
            in
            let e, handler =
              List_tokens.scan_compil (with_prefix "Signature:") e refined
            in
            let e, handler, c_compil =
              Preprocess.translate_c_compil (with_prefix "Compilation:") e
                handler refined
            in
            let () = error := e in
            handler, c_compil)
      in
      let nrules = Handler.nrules parameters !error handler in
      let nvars = Handler.nvars parameters !error handler in
      let nodes = Misc_sa.list_0_n (nrules + nvars - 1) in
      let nodes = List.rev_map Ckappa_sig.rule_id_of_int (List.rev nodes) in
      let quarks =
        run "quarks" (fun () ->
            let p = Remanent_parameters.set_prefix parameters "Quarks:" in
            let e, q = Quark.quarkify p !error handler c_compil in
            let e = Print_quarks.print_quarks p e handler q in
            let () = error := e in
            q)
      in
      let p_im = Remanent_parameters.set_prefix parameters "Influence_map:" in
      let wake, inhib =
        run "low" (fun () ->
            let e, wake, inhib =
              Influence_map.compute_influence_map p_im !error handler quarks
                nrules
            in
            let () = error := e in
            let () = txt_maps p_im handler c_compil wake inhib in
            let () = dot handler c_compil "low" (nodes, wake, inhib) in
            wake, inhib)
      in
      let wake, inhib =
        run "medium" (fun () ->
            let e, wake =
              Algebraic_construction.filter_influence p_im !error handler
                c_compil wake true
            in
            let e, inhib =
              Algebraic_construction.filter_influence p_im e handler c_compil
                inhib false
            in
            let () = error := e in
            let () = txt_maps p_im handler c_compil wake inhib in
            let () = dot handler c_compil "medium" (nodes, wake, inhib) in
            wake, inhib)
      in
      let bmap =
        run "bidirectional" (fun () ->
            let b =
              Bidirectional_influence_map.convert ~nrules ~nvars
                (nodes, wake, inhib)
            in
            let () =
              error := Bidirectional_influence_map.dump parameters handler !error b
            in
            b)
      in
      let () =
        run "local" (fun () ->
            let blackboard = ref (Local_influence_map.init_blackboard nrules nvars) in
            List.iteri
              (fun k (node, fwd, bwd, total) ->
                let e, im, bb =
                  Local_influence_map.explore_influence_map ?fwd ?bwd ~total
                    parameters !error !blackboard
                    (Ckappa_sig.rule_id_of_int node)
                    bmap
                in
                let () = error := e in
                let () = blackboard := bb in
                dot handler c_compil ("local_" ^ string_of_int k) im)
              locals)
      in
      let () =
        run "ode_flow" (fun () ->
            let e, _ =
              Ode_fragmentation.scan_rule_set parameters !error handler c_compil
            in
            error := e)
      in
      let () =
        run "ctmc_flow" (fun () ->
            let e, _ =
              Stochastic_classes.stochastic_classes parameters !error handler
                c_compil
            in
            error := e)
      in
      None
    with Stage_failed e -> Some e
  in
  let () =
    match
      Loggers.channel_of_logger parameters.Remanent_parameters_sig.profiler
    with
    | Some ch -> close_out ch
    | None -> ()
  in
  let names = List.sort compare (Array.to_list (Sys.readdir dir)) in
  let files =
    List.filter_map
      (fun n ->
        if n = "profiling.html" then
          None
        else
          Some (n, `String (read_file (Filename.concat dir n))))
      names
  in
  let base = [ "stages", `List (List.rev !results); "files", `Assoc files ] in
  match outcome with
  | None ->
    `Assoc (base @ [ "errors", Exception_without_parameter.to_json !error ])
  | Some e -> `Assoc (base @ [ "exn", `String (Printexc.to_string e) ])

let () =
  try
    while true do
      let line = input_line stdin in
      let answer =
        try
          let req = Yojson.Basic.from_string line in
          match Yojson.Basic.Util.member "cmd" req with
          | `String "influence" -> influence req
          | _ -> `Assoc [ "error", `String "unknown cmd" ]
        with e -> `Assoc [ "error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string answer);
      print_newline ()
    done
  with End_of_file -> ()
