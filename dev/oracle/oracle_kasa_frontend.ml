(* Phase 8a oracle: the KaSa frontend stages (docs/rust-rewrite/PLAN.md,
   Phase 8).

   One JSON request per line on stdin, one JSON answer per line on stdout.

   {"cmd":"frontend", "files": [FILE, ...], "syntax": "4"|"3", "dir": DIR,
    "unsafe": BOOL (default true), "trace": BOOL (default false),
    "cm_format": "DOT"|"GEPHI" (default "DOT")}

   sets the Config references KaSa reads (output directories = DIR, which
   must exist, contact map file "contact"), makes the KaSa parameters
   (Remanent_parameters.get_parameters ~called_from:KaSa) with the header
   fields made deterministic (command line [|"KaSa"; "oracle"|], launching
   date Unix.gmtime 0., time shift 0, hostname "host", version "VERSION",
   no Tk), and runs the stages as export.ml does:
     "parse"       Cli_init.get_ast_from_list_of_files (the files must parse:
                   a syntax error exits the oracle, as KaSa)
     "ckappa"      Prepreprocess.translate_compil, then a dump of the refined
                   compil with Print_ckappa (see dump_ckappa)
     "handler"     List_tokens.scan_compil, then Print_handler.print_handler
                   (prefix "Signature:")
     "c_compil"    Preprocess.translate_c_compil (prefix "Compilation:"),
                   then Print_cckappa.print_compil (prefix "Compilation:")
     "contact_map" Preprocess.export_contact_map, then dot_of_contact_map /
                   gexf_of_contact_map (empty scc map) with ?logger: a logger
                   on DIR/contact.dot or .gexf, as open_contact_map_file
                   makes it, closed after (the file name resolution of the
                   no-logger path is left to the binary comparison,
                   kasa_compare.py)
   Answer: {"stages": [{"stage": S, "out": STDOUT, "err": STDERR}, ...],
            "files": {NAME: CONTENT} (the files of DIR but profiling.html),
            "errors": Exception_without_parameter.to_json}
   plus "exn": Printexc.to_string e when a stage raises (the stages after it
   are not run). STDOUT/STDERR are the bytes written on fds 1 and 2 during
   the stage (formatters flushed after it). *)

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

(* the refined compil: every rule (label, the rule fields, Print_ckappa
   print_rule), variable (print_alg), observable (print_alg) and initial
   mixture (print_alg of KAPPA_INSTANCE: print_mixture is not exported),
   one per line *)
let dump_ckappa parameters error (compil : _ Ckappa_sig.compil) =
  let log = Remanent_parameters.get_logger parameters in
  let line s =
    let () = Loggers.fprintf log "%s" s in
    Loggers.print_newline log
  in
  let error =
    List.fold_left
      (fun error (label, _guard, (rule, _)) ->
        let () =
          line
            (Printf.sprintf "rule %s prefix=%i delta=%i %s bidir=%b"
               (match label with None -> "_" | Some (l, _) -> l)
               rule.Ckappa_sig.prefix rule.Ckappa_sig.delta
               (match rule.Ckappa_sig.interprete_delta with
               | Ckappa_sig.Direct -> "Direct"
               | Ckappa_sig.Reverse -> "Reverse")
               rule.Ckappa_sig.from_a_biderectional_rule)
        in
        let () = line ("ast: " ^ rule.Ckappa_sig.ast) in
        let () = line ("ast_no_rate: " ^ rule.Ckappa_sig.ast_no_rate) in
        let () = line ("original_ast: " ^ rule.Ckappa_sig.original_ast) in
        let () =
          line ("original_ast_no_rate: " ^ rule.Ckappa_sig.original_ast_no_rate)
        in
        let error = Print_ckappa.print_rule parameters error rule in
        let () = Loggers.print_newline log in
        let error =
          Print_ckappa.print_alg parameters error (fst rule.Ckappa_sig.k_def)
        in
        let () = Loggers.print_newline log in
        let error =
          match rule.Ckappa_sig.k_un with
          | None -> error
          | Some (k, _) ->
            let error = Print_ckappa.print_alg parameters error k in
            let () = Loggers.print_newline log in
            error
        in
        error)
      error compil.Ast.rules
  in
  let error =
    List.fold_left
      (fun error ((name, _), (alg, _)) ->
        let () = Loggers.fprintf log "var %s: " name in
        let error = Print_ckappa.print_alg parameters error alg in
        let () = Loggers.print_newline log in
        error)
      error compil.Ast.variables
  in
  let error =
    List.fold_left
      (fun error (alg, _) ->
        let () = Loggers.fprintf log "obs: " in
        let error = Print_ckappa.print_alg parameters error alg in
        let () = Loggers.print_newline log in
        error)
      error compil.Ast.observables
  in
  List.fold_left
    (fun error (_guard, (alg, _), init) ->
      let () = Loggers.fprintf log "init: " in
      let error = Print_ckappa.print_alg parameters error alg in
      let () = Loggers.fprintf log " " in
      let error =
        match init with
        | Ast.INIT_MIX (m, _) ->
          Print_ckappa.print_alg parameters error (Alg_expr.KAPPA_INSTANCE m)
        | Ast.INIT_TOK l ->
          let () =
            List.iter (fun (t, _) -> Loggers.fprintf log "%s " t) l
          in
          error
      in
      let () = Loggers.print_newline log in
      error)
    error compil.Ast.init

let frontend req =
  let field = Yojson.Basic.Util.member in
  let to_bool_d d j = match j with `Bool b -> b | _ -> d in
  let files =
    List.map Yojson.Basic.Util.to_string
      (Yojson.Basic.Util.to_list (field "files" req))
  in
  let dir = Yojson.Basic.Util.to_string (field "dir" req) in
  let syntax =
    match field "syntax" req with `String s -> s | _ -> "4"
  in
  let () = Config.syntax_version := syntax in
  let () = Config.unsafe := to_bool_d true (field "unsafe" req) in
  let () = Config.trace := to_bool_d false (field "trace" req) in
  let () =
    Config.contact_map_format :=
      match field "cm_format" req with `String s -> s | _ -> "DOT"
  in
  let () = Config.contact_map_file := "contact" in
  let () = Config.output_directory := dir in
  let () = Config.output_cm_directory := dir in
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
    r
  in
  let with_prefix p = Remanent_parameters.update_prefix parameters p in
  let outcome =
    match
      run "parse" (fun () ->
          Cli_init.get_ast_from_list_of_files syntax_version files)
    with
    | Error e -> Some e
    | Ok compil -> (
      match
        run "ckappa" (fun () ->
            let e, refined =
              Prepreprocess.translate_compil parameters !error compil
            in
            let () = error := e in
            let () = error := dump_ckappa parameters !error refined in
            refined)
      with
      | Error e -> Some e
      | Ok refined -> (
        match
          run "handler" (fun () ->
              let p = with_prefix "Signature:" in
              let e, handler = List_tokens.scan_compil p !error refined in
              let () = error := e in
              let () = error := Print_handler.print_handler p !error handler in
              handler)
        with
        | Error e -> Some e
        | Ok handler -> (
          match
            run "c_compil" (fun () ->
                let p = with_prefix "Compilation:" in
                let e, handler, c_compil =
                  Preprocess.translate_c_compil p !error handler refined
                in
                let () = error := e in
                let () =
                  error := Print_cckappa.print_compil p !error handler c_compil
                in
                handler)
          with
          | Error e -> Some e
          | Ok handler -> (
            match
              run "contact_map" (fun () ->
                  let e, cm =
                    Preprocess.export_contact_map parameters !error handler
                  in
                  let scc = Public_data.AccuracyMap.empty in
                  (* the logger KaSa's open_contact_map_file would make, but
                     closed afterwards (KaSa leaves the file open) *)
                  let gephi =
                    match Remanent_parameters.get_cm_format parameters with
                    | Remanent_parameters_sig.GEPHI -> true
                    | _ -> false
                  in
                  let ch =
                    open_out
                      (Filename.concat dir
                         (if gephi then "contact.gexf" else "contact.dot"))
                  in
                  let logger = Loggers.open_logger_from_channel ch in
                  let e =
                    if gephi then
                      Preprocess.gexf_of_contact_map ~logger parameters e
                        handler scc cm
                    else
                      Preprocess.dot_of_contact_map ~logger parameters e
                        handler scc cm
                  in
                  let () = close_out ch in
                  error := e)
            with
            | Error e -> Some e
            | Ok () -> None))))
  in
  (* the profiling logger (DIR/profiling.html) is closed and not compared *)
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
  let base =
    [ "stages", `List (List.rev !results); "files", `Assoc files ]
  in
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
          | `String "frontend" -> frontend req
          | _ -> `Assoc [ "error", `String "unknown cmd" ]
        with e -> `Assoc [ "error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string answer);
      print_newline ()
    done
  with End_of_file -> ()
