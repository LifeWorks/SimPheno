(* Phase 8a (F1) oracle: Prepreprocess.translate_compil.
   Usage: oracle_kasa_f1.exe SYNTAX FILE...
   Parses the files as KaSa does (Cli_init), runs
   Prepreprocess.translate_compil with the KaSa parameters, dumps the
   refined compil (same dump as oracle_kasa_frontend.ml's "ckappa" stage)
   and then the error log (Exception_without_parameter.to_json) on one line.
   Mirrored by rust/crates/kappa-kasa/examples/kasa_f1_dump.rs. *)

let dump_ckappa parameters error (compil : _ Ckappa_sig.compil) =
  let log = Remanent_parameters.get_logger parameters in
  let line s =
    let () = Loggers.fprintf log "%s" s in
    Loggers.print_newline log
  in
  let rec guard g =
    match g with
    | Logical_formulae.P (a, _) -> a
    | Logical_formulae.NOT g -> "!(" ^ guard g ^ ")"
    | Logical_formulae.AND (a, b) -> "(" ^ guard a ^ " & " ^ guard b ^ ")"
    | Logical_formulae.OR (a, b) -> "(" ^ guard a ^ " | " ^ guard b ^ ")"
    | Logical_formulae.IMPLY (a, b) -> "(" ^ guard a ^ " => " ^ guard b ^ ")"
    | Logical_formulae.True -> "T"
    | Logical_formulae.False -> "F"
  in
  let error =
    List.fold_left
      (fun error (label, g, (rule, pos)) ->
        let () =
          line
            (Printf.sprintf "rule %s prefix=%i delta=%i %s bidir=%b guard=%s pos=%s"
               (match label with None -> "_" | Some (l, p) -> l ^ "@" ^ Loc.to_string p)
               rule.Ckappa_sig.prefix rule.Ckappa_sig.delta
               (match rule.Ckappa_sig.interprete_delta with
               | Ckappa_sig.Direct -> "Direct"
               | Ckappa_sig.Reverse -> "Reverse")
               rule.Ckappa_sig.from_a_biderectional_rule
               (match g with None -> "_" | Some g -> guard g)
               (Loc.to_string pos ^ "/" ^ Loc.to_string rule.Ckappa_sig.position))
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
  let () =
    List.iter
      (fun agent ->
        let () =
          Loggers.fprintf log "sig %s %s:" agent.Ckappa_sig.agent_name
            (Loc.to_string agent.Ckappa_sig.agent_name_pos)
        in
        let rec aux i =
          match i with
          | Ckappa_sig.EMPTY_INTF -> ()
          | Ckappa_sig.PORT_SEP (p, i) ->
            let () =
              Loggers.fprintf log " %s[%s]%s" p.Ckappa_sig.port_name
                (String.concat ","
                   (List.map
                      (function None -> "#" | Some x -> x)
                      p.Ckappa_sig.port_int))
                (match p.Ckappa_sig.port_free with
                | None -> "?"
                | Some true -> "t"
                | Some false -> "f")
            in
            aux i
          | Ckappa_sig.COUNTER_SEP (c, i) ->
            let o x =
              match x with
              | None -> "N"
              | Some None -> "SN"
              | Some (Some i) -> string_of_int i
            in
            let () =
              Loggers.fprintf log " %s{%i,%s,%s}" c.Ckappa_sig.counter_sig_name
                c.Ckappa_sig.counter_sig_default
                (o c.Ckappa_sig.counter_sig_min)
                (o c.Ckappa_sig.counter_sig_max)
            in
            aux i
        in
        let () = aux agent.Ckappa_sig.ag_intf in
        Loggers.print_newline log)
      compil.Ast.signatures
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
  let error =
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
            let () = List.iter (fun (t, _) -> Loggers.fprintf log "%s " t) l in
            error
        in
        let () = Loggers.print_newline log in
        error)
      error compil.Ast.init
  in
  List.fold_left
    (fun error (((_, b, m, o), _) : (_, _) Ckappa_sig.perturbation) ->
      let () = Loggers.fprintf log "pert: " in
      let error =
        match b with
        | None -> error
        | Some (b, _) -> Print_ckappa.print_bool parameters error (b, Loc.dummy)
      in
      let error =
        List.fold_left
          (fun error m ->
            match m with
            | Ast.APPLY ((a, _), (r, _)) ->
              let () = Loggers.fprintf log " APPLY " in
              let error = Print_ckappa.print_alg parameters error a in
              let () = Loggers.fprintf log " " in
              Print_ckappa.print_rule parameters error r
            | Ast.UPDATE ((x, _), (a, _)) ->
              let () = Loggers.fprintf log " UPDATE %s " x in
              Print_ckappa.print_alg parameters error a
            | Ast.STOP l | Ast.SNAPSHOT (_, l) ->
              let () = Loggers.fprintf log " STOP/SNAP" in
              List.fold_left
                (fun error x ->
                  match x with
                  | Primitives.Str_pexpr (s, _) ->
                    let () = Loggers.fprintf log " \"%s\"" s in
                    error
                  | Primitives.Alg_pexpr (a, _) ->
                    let () = Loggers.fprintf log " " in
                    Print_ckappa.print_alg parameters error a)
                error l
            | _ ->
              let () = Loggers.fprintf log " OTHER" in
              error)
          error m
      in
      let error =
        match o with
        | None -> error
        | Some (b, _) ->
          let () = Loggers.fprintf log " post " in
          Print_ckappa.print_bool parameters error (b, Loc.dummy)
      in
      let () = Loggers.print_newline log in
      error)
    error compil.Ast.perturbations

let () =
  let syntax = Sys.argv.(1) in
  let files = List.tl (List.tl (Array.to_list Sys.argv)) in
  let () = Config.syntax_version := syntax in
  let parameters =
    Remanent_parameters.get_parameters ~called_from:Remanent_parameters_sig.KaSa
      ()
  in
  let syntax_version = Remanent_parameters.get_syntax_version parameters in
  let compil = Cli_init.get_ast_from_list_of_files syntax_version files in
  let error = Exception.empty_exceptions_caught_and_uncaught in
  let r =
    try
      let error, refined = Prepreprocess.translate_compil parameters error compil in
      Ok (dump_ckappa parameters error refined)
    with e -> Error e
  in
  let () = Format.pp_print_flush Format.std_formatter () in
  match r with
  | Ok error ->
    print_string
      (Yojson.Basic.to_string (Exception_without_parameter.to_json error));
    print_newline ()
  | Error e ->
    print_string ("EXN " ^ Printexc.to_string e);
    print_newline ()
