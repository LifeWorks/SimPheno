(* Phase 8a (F2) oracle: List_tokens.scan_compil, Handler, Print_handler.
   Usage: oracle_kasa_f2.exe SYNTAX TRACE FILE...
   Parses the files as KaSa does (Cli_init), runs
   Prepreprocess.translate_compil and List_tokens.scan_compil with the KaSa
   parameters (trace = TRACE, "0" or "1"), then prints
   - Print_handler.print_handler (prefix "Signature:"),
   - the answers of the Handler queries for every agent, site (one past the
     last too), state (one past the last too), guard parameter and mvbdu
     variable (see queries),
   - Print_handler.dot_of_contact_map and gexf_of_contact_map on the
     standard logger,
   - the error log (Exception_without_parameter.to_json) on one line.
   An exception of a query is printed (EXN ...) and the next query runs.
   The header fields of the parameters (command line, date, host, version)
   are made deterministic. Mirrored by
   rust/crates/kappa-kasa/examples/kasa_f2_dump.rs. *)

let det parameters =
  let m = parameters.Remanent_parameters_sig.marshalisable_parameters in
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

let queries parameters error handler =
  let log = Remanent_parameters.get_logger parameters in
  let line s =
    let () = Loggers.fprintf log "%s" s in
    Loggers.print_newline log
  in
  let error = ref error in
  let q name f =
    try
      let e, s = f !error in
      let () = error := e in
      line (name ^ " = " ^ s)
    with e -> line (name ^ " EXN " ^ Printexc.to_string e)
  in
  let b = string_of_bool and i = string_of_int in
  let site_str = function
    | Ckappa_sig.Internal s -> "I " ^ s
    | Ckappa_sig.Binding s -> "B " ^ s
    | Ckappa_sig.Counter s -> "C " ^ s
  in
  let state_str = function
    | Ckappa_sig.Internal s -> "I " ^ s
    | Ckappa_sig.Binding Ckappa_sig.C_Free -> "B free"
    | Ckappa_sig.Binding (Ckappa_sig.C_Lnk_type (a, s)) ->
      Printf.sprintf "B %s.%s" (Ckappa_sig.string_of_agent_name a) (Ckappa_sig.string_of_site_name s)
    | Ckappa_sig.Counter s -> "C " ^ i s
  in
  let ag = Ckappa_sig.agent_name_of_int and si = Ckappa_sig.site_name_of_int
  and stt = Ckappa_sig.state_index_of_int in
  let nagents = Ckappa_sig.int_of_agent_name (Handler.nagents parameters !error handler) in
  let nsites = Ckappa_sig.int_of_site_name (Handler.get_nsites handler) in
  let nguard = Ckappa_sig.int_of_guard_parameter (Handler.get_nr_guard_parameters handler) in
  let () =
    line (Printf.sprintf "nagents=%i nsites=%i nguard=%i nrules=%i nvars=%i" nagents nsites
            nguard (Handler.nrules parameters !error handler) (Handler.nvars parameters !error handler))
  in
  for a = 0 to nagents do
    let a_ = ag a in
    let pa = Printf.sprintf "agent %i" a in
    q (pa ^ " string_of_agent") (fun e -> Handler.string_of_agent parameters e handler a_);
    q (pa ^ " translate_agent") (fun e -> Handler.translate_agent parameters e handler a_);
    q (pa ^ " translate_agent_pos") (fun e ->
        Handler.translate_agent ~ml_pos:(Some ("f2", 1, 0, 0)) ~message:"msg" parameters e handler a_);
    q (pa ^ " info_of_agent") (fun e ->
        let e, (n, l, k) = Handler.info_of_agent parameters e handler (Obj.magic 0) a_ in
        e, Printf.sprintf "%s %s [%s]" n (Ckappa_sig.string_of_agent_name k) (String.concat "; " (List.map Loc.to_string l)));
    let e, last = (try Handler.last_site_of_agent parameters !error handler a_ with _ -> !error, si (-2)) in
    let () = error := e in
    let last = Ckappa_sig.int_of_site_name last in
    line (Printf.sprintf "%s last_site %i" pa last);
    q (pa ^ " complementary_interface") (fun e ->
        let e, l = Handler.complementary_interface parameters e handler a_ [si 0; si 2] in
        e, String.concat "," (List.map Ckappa_sig.string_of_site_name l));
    for s = 0 to last + 1 do
      let s_ = si s in
      let ps = Printf.sprintf "%s site %i" pa s in
      q (ps ^ " translate_site") (fun e ->
          let e, x = Handler.translate_site parameters e handler a_ s_ in e, site_str x);
      q (ps ^ " is_binding_site") (fun e ->
          let e, x = Handler.is_binding_site parameters e handler a_ s_ in e, b x);
      q (ps ^ " is_internal_site") (fun e ->
          let e, x = Handler.is_internal_site parameters e handler a_ s_ in e, b x);
      q (ps ^ " is_counter") (fun e ->
          let e, x = Handler.is_counter parameters e handler a_ s_ in e, b x);
      q (ps ^ " string_of_site") (fun e -> Handler.string_of_site parameters e handler a_ s_);
      q (ps ^ " string_of_site_p") (fun e ->
          Handler.string_of_site parameters e handler ~add_parentheses:true a_ s_);
      q (ps ^ " string_of_site_state0") (fun e ->
          Handler.string_of_site parameters e handler ~state:(stt 0) a_ s_);
      q (ps ^ " string_of_site_contact_map") (fun e ->
          Handler.string_of_site_contact_map parameters e handler a_ s_);
      q (ps ^ " file_name") (fun e -> Handler.string_of_site_in_file_name parameters e handler a_ s_);
      q (ps ^ " update_views") (fun e -> Handler.string_of_site_update_views parameters e handler a_ s_);
      q (ps ^ " has_a_binding_state") (fun e ->
          let e, x = Handler.has_a_binding_state parameters e handler a_ s_ in e, b x);
      q (ps ^ " state_list") (fun e ->
          let e, l = Handler.state_list parameters handler e a_ s_ in
          e, String.concat "," (List.map Ckappa_sig.string_of_state_index l));
      let e, last_st = (try Handler.last_state_of_site parameters !error handler a_ s_ with _ -> !error, stt (-2)) in
      let () = error := e in
      let last_st = Ckappa_sig.int_of_state_index last_st in
      line (Printf.sprintf "%s last_state %i" ps last_st);
      for st = 0 to last_st + 1 do
        let st_ = stt st in
        let pst = Printf.sprintf "%s state %i" ps st in
        q (pst ^ " translate_state") (fun e ->
            let e, x = Handler.translate_state parameters e handler a_ s_ st_ in e, state_str x);
        q (pst ^ " string_of_state") (fun e -> Handler.string_of_state parameters e handler a_ s_ st_);
        q (pst ^ " fully") (fun e ->
            Handler.string_of_state_fully_deciphered parameters e handler a_ s_ st_);
        q (pst ^ " dual") (fun e ->
            let e, x = Handler.dual parameters e handler a_ s_ st_ in
            e, (match x with None -> "None" | Some (x, y, z) -> Printf.sprintf "%s.%s.%s" (Ckappa_sig.string_of_agent_name x) (Ckappa_sig.string_of_site_name y) (Ckappa_sig.string_of_state_index z)));
        (match Handler.dual parameters !error handler a_ s_ st_ with
        | _, Some (a', s', _) ->
          q (pst ^ " id_of_binding_type") (fun e ->
              let e, x = Handler.id_of_binding_type parameters e handler a_ s_ a' s' in e, Ckappa_sig.string_of_state_index x)
        | _, None -> ())
      done
    done;
    for v = 0 to nsites + nguard do
      let v_ = Ckappa_sig.mvbdu_var_of_int v in
      let pv = Printf.sprintf "%s var %i" pa v in
      q (pv ^ " natural") (fun e ->
          Handler.string_of_site_or_guard_in_natural_language parameters e handler a_ v_);
      q (pv ^ " contact_map") (fun e ->
          Handler.string_of_site_or_guard_contact_map parameters e handler a_ v_);
      q (pv ^ " with_guard 1") (fun e ->
          Handler.string_of_state_fully_deciphered_with_guard parameters e handler a_ v_ (stt 1))
    done
  done;
  !error

let () =
  let syntax = Sys.argv.(1) in
  let trace = Sys.argv.(2) = "1" in
  let files = List.tl (List.tl (List.tl (Array.to_list Sys.argv))) in
  let () = Config.syntax_version := syntax in
  let () = Config.trace := trace in
  let parameters =
    det (Remanent_parameters.get_parameters ~called_from:Remanent_parameters_sig.KaSa ())
  in
  let syntax_version = Remanent_parameters.get_syntax_version parameters in
  let compil = Cli_init.get_ast_from_list_of_files syntax_version files in
  let error = Exception.empty_exceptions_caught_and_uncaught in
  let log = Remanent_parameters.get_logger parameters in
  let r =
    try
      let error, refined = Prepreprocess.translate_compil parameters error compil in
      let error, handler = List_tokens.scan_compil parameters error refined in
      let error =
        Print_handler.print_handler
          (Remanent_parameters.update_prefix parameters "Signature:")
          error handler
      in
      let error = queries parameters error handler in
      let error = Print_handler.dot_of_contact_map ~loggers:log parameters error handler in
      let error = Print_handler.gexf_of_contact_map ~loggers:log parameters error handler in
      Ok error
    with e -> Error e
  in
  let () = Format.pp_print_flush Format.std_formatter () in
  match r with
  | Ok error ->
    print_string (Yojson.Basic.to_string (Exception_without_parameter.to_json error));
    print_newline ()
  | Error e ->
    print_string ("EXN " ^ Printexc.to_string e);
    print_newline ()
