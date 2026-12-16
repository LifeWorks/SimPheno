(* Phase 7 oracle for the infra crates (kappa-logging, kappa-params):
   Loggers, Exception(_without_parameter), Remanent_parameters,
   StoryProfiling, Graph_loggers.  Protocol: one JSON request per line on
   stdin, one JSON answer per line (docs/rust-rewrite/ORACLE.md).

   Commands:
   - {"cmd":"loggers","dir":D,"ops":[...]}: Loggers on buffer formatters,
     file channels (D/o_<i>), circular/infinite buffers.  Answer: a
     snapshot after each op (buffer lengths, file sizes on disk), the final
     buffer and file contents (esc_bytes) and the [to_json] outputs.
   - {"cmd":"exn","exns":[...],"jsons":[...]}: Printexc.to_string,
     exn_to_json, stringlist_of_exception, exn_of_json.
   - {"cmd":"errors","ops":[...]}: Exception.warn & co on a parameters
     record whose logger is a buffer.
   - {"cmd":"profiling","ops":[...]}: StoryProfiling.StoryStats.
   - {"cmd":"graph", ...}: Graph_loggers (step 3). *)

let esc_bytes s =
  let b = Buffer.create (String.length s) in
  String.iter
    (fun c ->
      if Char.code c >= 0x80 || c = '\\' then
        Buffer.add_string b (Printf.sprintf "\\x%02X" (Char.code c))
      else
        Buffer.add_char b c)
    s;
  Buffer.contents b

let to_int = Yojson.Basic.Util.to_int
let to_list = Yojson.Basic.Util.to_list
let to_str = Yojson.Basic.Util.to_string
let field = Yojson.Basic.Util.member

let to_float j =
  match j with
  | `String s -> Int64.float_of_bits (Int64.of_string ("0x" ^ s))
  | `Int i -> float_of_int i
  | `Float f -> f
  | _ -> failwith "float expected"

let opt f = function `Null -> None | x -> Some (f x)

let mode_of_string = function
  | "Matrix" -> Loggers.Matrix
  | "HTML_Graph" -> Loggers.HTML_Graph
  | "Js_Graph" -> Loggers.Js_Graph
  | "HTML" -> Loggers.HTML
  | "HTML_Tabular" -> Loggers.HTML_Tabular
  | "DOT" -> Loggers.DOT
  | "TXT" -> Loggers.TXT
  | "TXT_Tabular" -> Loggers.TXT_Tabular
  | "XLS" -> Loggers.XLS
  | "Octave" -> Loggers.Octave
  | "Matlab" -> Loggers.Matlab
  | "Maple" -> Loggers.Maple
  | "Mathematica" -> Loggers.Mathematica
  | "SBML" -> Loggers.SBML
  | "DOTNET" -> Loggers.DOTNET
  | "Json" -> Loggers.Json
  | "GEPHI" -> Loggers.GEPHI
  | s -> failwith ("mode " ^ s)

let mode j = opt (fun j -> mode_of_string (to_str j)) j

(* formatter ops inside a %t *)
let run_fops f ops =
  List.iter
    (fun op ->
      match to_list op with
      | [ `String "str"; `String s ] -> Format.pp_print_string f s
      | [ `String "open"; i; `String k ] ->
        let i = to_int i in
        (match k with
        | "h" -> Format.pp_open_hbox f ()
        | "v" -> Format.pp_open_vbox f i
        | "hv" -> Format.pp_open_hvbox f i
        | "hov" -> Format.pp_open_hovbox f i
        | _ -> Format.pp_open_box f i)
      | [ `String "close" ] -> Format.pp_close_box f ()
      | [ `String "space" ] -> Format.pp_print_space f ()
      | [ `String "cut" ] -> Format.pp_print_cut f ()
      | [ `String "break"; w; o ] -> Format.pp_print_break f (to_int w) (to_int o)
      | [ `String "flush" ] -> Format.pp_print_flush f ()
      | [ `String "newline" ] -> Format.pp_print_newline f ()
      | [ `String "force" ] -> Format.pp_force_newline f ()
      | _ -> failwith "fop")
    ops

(* a printf argument as an untyped value *)
let arg_of_json j : Obj.t =
  match to_list j with
  | [ `String "s"; `String s ] -> Obj.repr s
  | [ `String "i"; i ] -> Obj.repr (to_int i)
  | [ `String "f"; x ] -> Obj.repr (to_float x)
  | [ `String "c"; `String s ] -> Obj.repr s.[0]
  | [ `String "b"; `Bool b ] -> Obj.repr b
  | [ `String "t"; `List ops ] -> Obj.repr (fun f -> run_fops f ops)
  | _ -> failwith "arg"

(* apply a printing function expecting a format string of the run-time
   string [s] to the untyped arguments *)
let format_of_string_dyn (s : string) : ('a, 'b, 'c) format =
  match CamlinternalFormat.fmt_ebb_of_string s with
  | CamlinternalFormat.Fmt_EBB fmt ->
    Obj.magic (CamlinternalFormatBasics.Format (fmt, s))

let apply_args (k : Obj.t) (args : Obj.t list) =
  let r = List.fold_left (fun k a -> (Obj.magic k : Obj.t -> Obj.t) a) k args in
  ignore r

let file_size path =
  try (Unix.stat path).Unix.st_size with Unix.Unix_error _ -> -1

let read_file path =
  try
    let ic = open_in_bin path in
    let n = in_channel_length ic in
    let s = really_input_string ic n in
    close_in ic;
    s
  with Sys_error _ -> ""

(* ---------------- loggers ---------------- *)

let handle_loggers dir ops =
  let bufs = ref [||] in
  let chans = ref [||] in
  let loggers = ref [||] in
  let outs = ref [] in
  let push a x =
    a := Array.append !a [| x |];
    Array.length !a - 1
  in
  let lg j = !loggers.(to_int j) in
  let sinkf j = snd !bufs.(to_int j) in
  let snaps = ref [] in
  List.iter
    (fun op ->
      (match to_list op with
      | [ `String "buf" ] ->
        let b = Buffer.create 16 in
        ignore (push bufs (b, Format.formatter_of_buffer b))
      | [ `String "chan" ] ->
        let path = Filename.concat dir ("o_" ^ string_of_int (Array.length !chans)) in
        ignore (push chans (path, open_out path))
      | [ `String "open_fmt"; m; s ] ->
        ignore (push loggers (Loggers.open_logger_from_formatter ?mode:(mode m) (sinkf s)))
      | [ `String "open_chan"; m; c ] ->
        ignore
          (push loggers
             (Loggers.open_logger_from_channel ?mode:(mode m) (snd !chans.(to_int c))))
      | [ `String "open_circ"; m; size ] ->
        ignore
          (push loggers
             (Loggers.open_circular_buffer ?mode:(mode m) ?size:(opt to_int size) ()))
      | [ `String "open_inf"; m ] ->
        ignore (push loggers (Loggers.open_infinite_buffer ?mode:(mode m) ()))
      | [ `String "dummy_txt" ] -> ignore (push loggers Loggers.dummy_txt_logger)
      | [ `String "dummy_html" ] -> ignore (push loggers Loggers.dummy_html_logger)
      | [ `String "fprintf"; l; `String fmt; `List args ] ->
        let k = Loggers.fprintf (lg l) (format_of_string_dyn fmt) in
        apply_args (Obj.repr k) (List.map arg_of_json args)
      | [ `String "newline"; l ] -> Loggers.print_newline (lg l)
      | [ `String "cell"; l; `String s ] -> Loggers.print_cell (lg l) s
      | [ `String "open_row"; l ] -> Loggers.open_row (lg l)
      | [ `String "close_row"; l ] -> Loggers.close_row (lg l)
      | [ `String "space"; l ] -> Loggers.print_breakable_space (lg l)
      | [ `String "hint"; l ] -> Loggers.print_breakable_hint (lg l)
      | [ `String "flush"; l ] -> Loggers.flush_logger (lg l)
      | [ `String "close"; l ] -> Loggers.close_logger (lg l)
      | [ `String "flush_buffer"; l; s ] -> Loggers.flush_buffer (lg l) (sinkf s)
      | [ `String "flush_and_clean"; l; s ] -> Loggers.flush_and_clean (lg l) (sinkf s)
      | [ `String "to_json"; l ] ->
        let j = Loggers.to_json (lg l) in
        let back =
          try String.concat "|" (Loggers.of_json j) with e -> Printexc.to_string e
        in
        outs := `String (esc_bytes (Yojson.Basic.to_string j ^ "#" ^ back)) :: !outs
      | [ `String "redirect"; l; s ] -> ignore (push loggers (Loggers.redirect (lg l) (sinkf s)))
      | [ `String "print_as"; l; `List fops ] -> Loggers.print_as_logger (lg l) (fun f -> run_fops f fops)
      | [ `String "binding"; l; sym; `String a; `String s ] ->
        Loggers.print_binding_type (lg l) ?binding_type_symbol:(opt to_str sym) ~agent_name:a
          ~site_name:s ()
      | [ `String "dump_json"; l; l2 ] -> Loggers.dump_json (lg l) (Loggers.to_json (lg l2))
      | [ `String "close_chan"; c ] -> close_out (snd !chans.(to_int c))
      | [ `String "flush_chan"; c ] -> flush (snd !chans.(to_int c))
      | [ `String "fmt_flush"; s ] -> Format.pp_print_flush (sinkf s) ()
      | [ `String "encoding"; l ] ->
        let e = Loggers.get_encoding_format (lg l) in
        let m = Loggers.FormatMap.add e 1 Loggers.FormatMap.empty in
        outs := `Int (Loggers.FormatMap.find e m) :: !outs
      | _ -> failwith ("logger op " ^ Yojson.Basic.to_string op));
      snaps :=
        `List
          (List.map (fun (b, _) -> `Int (Buffer.length b)) (Array.to_list !bufs)
          @ List.map (fun (p, _) -> `Int (file_size p)) (Array.to_list !chans))
        :: !snaps)
    ops;
  let files = List.map (fun (p, _) -> `String (esc_bytes (read_file p))) (Array.to_list !chans) in
  Array.iter (fun (_, c) -> close_out c) !chans;
  `Assoc
    [
      "snaps", `List (List.rev !snaps);
      "bufs", `List (List.map (fun (b, _) -> `String (esc_bytes (Buffer.contents b))) (Array.to_list !bufs));
      "files", `List files;
      "outs", `List (List.rev !outs);
    ]

(* ---------------- exceptions ---------------- *)

let loc_of_json j =
  match to_list j with
  | [ `String file; l1; c1; l2; c2 ] ->
    {
      Loc.file;
      Loc.from_position = { Loc.line = to_int l1; Loc.chr = to_int c1 };
      Loc.to_position = { Loc.line = to_int l2; Loc.chr = to_int c2 };
    }
  | _ -> failwith "loc"

let unix_error_of_json = function
  | `Int i -> Unix.EUNKNOWNERR i
  | j -> JsonUtil.to_unix_error (`Assoc [ to_str j, `Null ])

let rec exn_of_spec j =
  match to_list j with
  | [ `String "Exit" ] -> Exit
  | [ `String "Not_found" ] -> Not_found
  | [ `String "Failure"; `String s ] -> Failure s
  | [ `String "Invalid_argument"; `String s ] -> Invalid_argument s
  | [ `String "Sys.Break" ] -> Sys.Break
  | [ `String "Sys_error"; `String s ] -> Sys_error s
  | [ `String "Stack_overflow" ] -> Stack_overflow
  | [ `String "Out_of_memory" ] -> Out_of_memory
  | [ `String "End_of_file" ] -> End_of_file
  | [ `String "Division_by_zero" ] -> Division_by_zero
  | [ `String "Arg.Bad"; `String s ] -> Arg.Bad s
  | [ `String "Arg.Help"; `String s ] -> Arg.Help s
  | [ `String "Stack.Empty" ] -> Stack.Empty
  | [ `String "Queue.Empty" ] -> Queue.Empty
  | [ `String "Stream.Error"; `String s ] -> Stream.Error s
  | [ `String "Stream.Failure" ] -> Stream.Failure
  | [ `String "Parse_error" ] -> Parsing.Parse_error
  | [ `String "Scan_failure"; `String s ] -> Scanf.Scan_failure s
  | [ `String "Lazy.Undefined" ] -> Lazy.Undefined
  | [ `String "Unix_error"; e; `String f; `String a ] -> Unix.Unix_error (unix_error_of_json e, f, a)
  | [ `String "Type_error"; `String s; js ] -> Yojson.Basic.Util.Type_error (s, js)
  | [ `String "Uncaught"; f; m; e ] ->
    Exception_without_parameter.Uncaught_exception
      (Exception_without_parameter.build_uncaught_exception ?file_name:(opt to_str f)
         ?message:(opt to_str m) (exn_of_spec e))
  | [ `String "Caught"; f; m; e; `List st ] ->
    Exception_without_parameter.Caught_exception
      (Exception_without_parameter.build_caught_exception (opt to_str f) (opt to_str m)
         (exn_of_spec e) (List.map to_str st))
  | _ -> failwith "exn spec"

let exn_info e =
  let sl = Exception_without_parameter.stringlist_of_exception e [ "<stack>" ] in
  let errs =
    Exception_without_parameter.add_uncaught_error
      (Exception_without_parameter.build_uncaught_exception e)
      Exception_without_parameter.empty_exceptions_caught_and_uncaught
  in
  let j = Exception_without_parameter.to_json errs in
  let back =
    try
      match
        Exception_without_parameter.get_uncaught_exception_list
          (Exception_without_parameter.of_json j)
      with
      | [ u ] ->
        Printexc.to_string (Exception_without_parameter.Uncaught_exception u)
        ^ "/"
        ^ String.concat "|" (Exception_without_parameter.stringlist_of_uncaught u [])
      | _ -> "?"
    with e -> "raised " ^ Printexc.to_string e
  in
  `List
    [
      `String (esc_bytes (Printexc.to_string e));
      `String (esc_bytes (Yojson.Basic.to_string j));
      `String (esc_bytes (String.concat "|" sl));
      `String (esc_bytes back);
    ]

let handle_exn req =
  let exns = List.map (fun j -> exn_info (exn_of_spec j)) (to_list (field "exns" req)) in
  let jsons =
    List.map
      (fun j ->
        let r2 =
          try
            let e = Exception_without_parameter.of_json j in
            "ok " ^ Yojson.Basic.to_string (Exception_without_parameter.to_json e)
          with e -> "raised " ^ Printexc.to_string e
        in
        `String (esc_bytes r2))
      (to_list (field "jsons" req))
  in
  `Assoc [ "exns", `List exns; "jsons", `List jsons ]

(* ---------------- parameters with buffer loggers ---------------- *)

let buffer_parameters () =
  let p = Remanent_parameters.get_parameters ~called_from:Remanent_parameters_sig.Server () in
  let b1 = Buffer.create 16 and b2 = Buffer.create 16 and b3 = Buffer.create 16 in
  let f1 = Format.formatter_of_buffer b1
  and f2 = Format.formatter_of_buffer b2
  and f3 = Format.formatter_of_buffer b3 in
  let saves = ref [] in
  let phases = ref [] in
  let p =
    {
      p with
      Remanent_parameters_sig.logger = Loggers.open_logger_from_formatter f1;
      Remanent_parameters_sig.profiler =
        Loggers.open_logger_from_formatter ~mode:Loggers.HTML_Tabular f2;
      Remanent_parameters_sig.compression_status = Loggers.open_logger_from_formatter f3;
      Remanent_parameters_sig.save_error_list =
        (fun e ->
          saves :=
            List.length (Exception_without_parameter.get_uncaught_exception_list e) :: !saves);
      Remanent_parameters_sig.save_current_phase_title = (fun s -> phases := s :: !phases);
    }
  in
  p, [ b1, f1; b2, f2; b3, f3 ], saves, phases

let set_unsafe p b =
  {
    p with
    Remanent_parameters_sig.marshalisable_parameters =
      {
        p.Remanent_parameters_sig.marshalisable_parameters with
        Remanent_parameters_sig.unsafe = b;
      };
  }

let finish_buffers bufs =
  `List
    (List.map
       (fun (b, f) ->
         Format.pp_print_flush f ();
         `String (esc_bytes (Buffer.contents b)))
       bufs)

let handle_errors ops =
  let p, bufs, saves, _ = buffer_parameters () in
  let p = ref p in
  let error = ref Exception.empty_exceptions_caught_and_uncaught in
  let outs = ref [] in
  let out s = outs := `String (esc_bytes s) :: !outs in
  List.iter
    (fun op ->
      try
        match to_list op with
        | [ `String "warn"; `String file; line; `String message; pos; e; to_ui ] ->
          let error', () =
            Exception.warn !p !error ?to_ui:(opt Yojson.Basic.Util.to_bool to_ui)
              (file, to_int line, 0, 0) ~message ?pos:(opt loc_of_json pos) (exn_of_spec e) ()
          in
          error := error'
        | [ `String "print_for_kasim" ] -> Exception.print_for_KaSim !p !error
        | [ `String "print" ] -> Exception.print !p !error
        | [ `String "print_light" ] -> Exception.print_errors_light_for_kasim !p !error
        | [ `String "wrap"; `String s; so; e ] ->
          error := Exception.wrap !p !error s (opt to_str so) (exn_of_spec e)
        | [ `String "check_point"; `Bool same; `String file; line; `String message; e ] ->
          let error' =
            if same then
              !error
            else
              fst (Exception.warn !p !error (file, to_int line, 0, 0) (Failure "cp") ())
          in
          error :=
            Exception.check_point Exception.warn !p !error error' (file, to_int line, 0, 0) ~message
              (exn_of_spec e)
        | [ `String "to_json" ] ->
          let j = Exception_without_parameter.to_json !error in
          let back =
            try Yojson.Basic.to_string (Exception_without_parameter.to_json (Exception_without_parameter.of_json j))
            with e -> Printexc.to_string e
          in
          out (Yojson.Basic.to_string j ^ "#" ^ back)
        | [ `String "is_empty" ] ->
          out (string_of_bool (Exception.is_empty_exceptions_caught_and_uncaught !error))
        | [ `String "update_prefix"; `String s ] -> p := Remanent_parameters.update_prefix !p s
        | [ `String "set_unsafe"; `Bool b ] -> p := set_unsafe !p b
        | [ `String "reset" ] -> error := Exception.empty_exceptions_caught_and_uncaught
        | _ -> failwith "errors op"
      with
      | Failure s when s = "errors op" -> failwith s
      | e -> out ("raised " ^ Printexc.to_string e))
    ops;
  `Assoc
    [
      "bufs", finish_buffers bufs;
      "outs", `List (List.rev !outs);
      "saves", `List (List.rev_map (fun i -> `Int i) !saves);
    ]

(* ---------------- profiling ---------------- *)

let step_kind_of_json j =
  let open StoryProfiling in
  match to_list j with
  | [ `String "Dummy" ] -> Dummy
  | [ `String "Beginning" ] -> Beginning
  | [ `String "Collect_traces" ] -> Collect_traces
  | [ `String "Causal_compression" ] -> Causal_compression
  | [ `String "Weak_compression" ] -> Weak_compression
  | [ `String "Strong_compression" ] -> Strong_compression
  | [ `String "Iteration"; i ] -> Iteration (to_int i)
  | [ `String "Story"; i ] -> Story (to_int i)
  | [ `String "Partial_order_reduction" ] -> Partial_order_reduction
  | [ `String "Siphon_detection" ] -> Siphon_detection
  | [ `String "Decompose_initial_state" ] -> Decompose_initial_state
  | [ `String "Agent_ids_disambiguation" ] -> Agent_ids_disambiguation
  | [ `String "Pseudo_inverse_deletion" ] -> Pseudo_inverse_deletion
  | [ `String "Remove_events_after_last_observable" ] -> Remove_events_after_last_observable
  | [ `String "Compression" ] -> Compression
  | [ `String "Build_grid" ] -> Build_grid
  | [ `String "Build_configuration" ] -> Build_configuration
  | [ `String "Transitive_closure" ] -> Transitive_closure
  | [ `String "Graph_reduction" ] -> Graph_reduction
  | [ `String "Graph_conversion" ] -> Graph_conversion
  | [ `String "Cannonic_form_computation" ] -> Cannonic_form_computation
  | [ `String "Store_trace" ] -> Store_trace
  | [ `String "Removing_blacklisted_events" ] -> Removing_blacklisted_events
  | [ `String "Blacklisting_events" ] -> Blacklisting_events
  | [ `String "Global_initialization" ] -> Global_initialization
  | [ `String "Domains_initialization" ] -> Domains_initialization
  | [ `String "Domain_initialization"; `String s ] -> Domain_initialization s
  | [ `String "Apply_rule"; i ] -> Apply_rule (to_int i)
  | [ `String "Initial_state"; i ] -> Initial_state (to_int i)
  | [ `String "Scan_rule_static"; i ] -> Scan_rule_static (to_int i)
  | [ `String "Scan_rule_dynamic"; i ] -> Scan_rule_dynamic (to_int i)
  | [ `String "Regular_influences" ] -> Regular_influences
  | [ `String "Side_effects_influences" ] -> Side_effects_influences
  | [ `String "Merge_influences" ] -> Merge_influences
  | [ `String "KaSim_compilation" ] -> KaSim_compilation
  | [ `String "KaSa_precompilation" ] -> KaSa_precompilation
  | [ `String "KaSa_lexing" ] -> KaSa_lexing
  | [ `String "KaSa_linking" ] -> KaSa_linking
  | [ `String "Influence_map"; `String s ] -> Influence_map s
  | [ `String "Internal_influence_map"; `String s ] -> Internal_influence_map s
  | [ `String "LKappa_signature" ] -> LKappa_signature
  | _ -> failwith "step kind"

let handle_profiling ops =
  let module S = StoryProfiling.StoryStats in
  let p, bufs, saves, phases = buffer_parameters () in
  let error = ref Exception.empty_exceptions_caught_and_uncaught in
  let log = ref (S.init_log_info ()) in
  let saved = ref [] in
  let outs = ref [] in
  let out s = outs := `String (esc_bytes s) :: !outs in
  let size j = opt (fun j -> let i = to_int j in fun () -> i) j in
  List.iter
    (fun op ->
      try
        match to_list op with
        | [ `String "add"; k; s ] ->
          let e, l = S.add_event p !error (step_kind_of_json k) (size s) !log in
          error := e;
          log := l
        | [ `String "close"; k; s ] ->
          let e, l = S.close_event p !error (step_kind_of_json k) (size s) !log in
          error := e;
          log := l
        | [ `String "add_opt"; k ] ->
          let e, l = S.add_event_opt p !error (opt step_kind_of_json k) None !log in
          error := e;
          log := l
        | [ `String "close_opt"; k ] ->
          let e, l = S.close_event_opt p !error (opt step_kind_of_json k) None !log in
          error := e;
          log := l
        | [ `String "dump_complete" ] -> S.dump_complete_log p !log
        | [ `String "dump_short" ] -> S.dump_short_log p !log
        | [ `String "inc_branch" ] -> log := S.inc_branch !log
        | [ `String "inc_cut" ] -> log := S.inc_cut !log
        | [ `String "case"; `String w; i ] ->
          let i = to_int i in
          log :=
            (match w with
            | "up" -> S.add_propagation_case_up i !log
            | "down" -> S.add_propagation_case_down i !log
            | "look_up" -> S.add_look_up_case i !log
            | _ -> S.add_look_down_case i !log)
        | [ `String "reset_log" ] -> log := S.reset_log !log
        | [ `String "save" ] -> saved := !log :: !saved
        | [ `String "restore" ] ->
          (match !saved with
          | h :: t ->
            log := h;
            saved := t
          | [] -> ())
        | [ `String "copy" ] -> log := S.copy !log
        | [ `String "to_json" ] -> out (Yojson.Basic.to_string (S.log_info_to_json !log))
        | [ `String "of_json"; j ] -> log := S.log_info_of_json j
        | [ `String "set_time" ] -> log := S.set_time !log
        | [ `String "set_step_time" ] -> log := S.set_step_time !log
        | [ `String "set_story_research_time" ] -> log := S.set_story_research_time !log
        | [ `String "tick" ] ->
          let b, l = S.tick !log in
          log := l;
          out (string_of_bool b)
        | [ `String "close_logger" ] -> S.close_logger p
        | [ `String "flush_logger" ] -> S.flush_logger p
        | [ `String "noop"; `String w ] ->
          log :=
            (match w with
            | "a" -> S.inc_n_kasim_events !log
            | "b" -> S.set_global_cut 3 !log
            | "c" -> S.set_grid_generation !log
            | _ -> S.inc_k_cut_events 2 !log)
        | [ `String "string_of"; k ] -> out (StoryProfiling.string_of_step_kind (step_kind_of_json k))
        | _ -> failwith "profiling op"
      with
      | Failure s when s = "profiling op" || s = "step kind" -> failwith s
      | e -> out ("raised " ^ Printexc.to_string e))
    ops;
  `Assoc
    [
      "bufs", finish_buffers bufs;
      "outs", `List (List.rev !outs);
      "saves", `List (List.rev_map (fun i -> `Int i) !saves);
      "phases", `List (List.rev_map (fun s -> `String s) !phases);
      "errors", `String (esc_bytes (Yojson.Basic.to_string (Exception_without_parameter.to_json !error)));
    ]

(* ---------------- graph loggers ---------------- *)

(* directives are given in Graph_json's format, as a list of pairs *)
let directives_of_json d =
  let d = `Assoc (List.map (fun p -> match to_list p with [ k; v ] -> to_str k, v | _ -> failwith "pair") (to_list d)) in
  match
    Graph_json.of_json
      (`Assoc [ "nodes", `List [ `Assoc [ "id", `String ""; "directives", d ] ]; "edges", `List [] ])
  with
  | [ (_, d) ], _ -> d
  | _ -> failwith "directives"

let linestyle_of_string = function
  | "Plain" -> Graph_loggers_sig.Plain
  | "Dotted" -> Graph_loggers_sig.Dotted
  | _ -> Graph_loggers_sig.Dashed

let modes_of_json j = List.map (fun j -> mode_of_string (to_str j)) (to_list j)

let handle_graph req =
  let b = Buffer.create 16 in
  let f = Format.formatter_of_buffer b in
  let m = mode (field "mode" req) in
  let inf = field "sink" req = `String "inf" in
  let l =
    if inf then
      Loggers.open_infinite_buffer ?mode:m ()
    else
      Loggers.open_logger_from_formatter ?mode:m f
  in
  let g = Graph_loggers_sig.extend_logger l in
  let outs = ref [] in
  let out s = outs := `String (esc_bytes s) :: !outs in
  List.iter
    (fun op ->
      match to_list op with
      | [ `String "preamble"; fi; fo; `List header; `String title ] ->
        Graph_loggers.print_graph_preamble g ~filter_in:(opt modes_of_json fi)
          ~filter_out:(modes_of_json fo) ~header:(List.map to_str header) title
      | [ `String "foot" ] -> Graph_loggers.print_graph_foot g
      | [ `String "comment"; fi; fo; `String s ] ->
        Graph_loggers.print_comment g ~filter_in:(opt modes_of_json fi) ~filter_out:(modes_of_json fo) s
      | [ `String "open_asso" ] -> Graph_loggers.open_asso g
      | [ `String "close_asso" ] -> Graph_loggers.close_asso g
      | [ `String "asso"; `String s1; `String s2 ] -> Graph_loggers.print_asso g s1 s2
      | [ `String "node"; d; `String id ] ->
        Graph_loggers.print_node g ~directives:(directives_of_json d) id
      | [ `String "edge"; d; `String prefix; `String id1; `String id2 ] ->
        Graph_loggers.print_edge g ~directives:(directives_of_json d) ~prefix id1 id2
      | [ `String "one_to_n"; d; `String s1; `String sn; `String id; `List ids ] ->
        Graph_loggers.print_one_to_n_relation g ~directives:(directives_of_json d)
          ~style_one:(linestyle_of_string s1) ~style_n:(linestyle_of_string sn) id
          (List.map to_str ids)
      | [ `String "refresh" ] -> Graph_loggers_sig.refresh_id g
      | [ `String "newline" ] -> Loggers.print_newline l
      | [ `String "graph_json" ] ->
        let j = Graph_json.to_json (Graph_loggers_sig.graph_of_logger g) in
        let back = Yojson.Basic.to_string (Graph_json.to_json (Graph_json.of_json j)) in
        out (Yojson.Basic.to_string j ^ "#" ^ back)
      | [ `String "of_json"; `String txt ] ->
        let j = Yojson.Basic.from_string txt in
        out
          (try Yojson.Basic.to_string (Graph_json.to_json (Graph_json.of_json j))
           with e -> "raised " ^ Printexc.to_string e)
      | [ `String "id"; `String s ] -> outs := `Int (Graph_loggers_sig.int_of_string_id g s) :: !outs
      | _ -> failwith ("graph op " ^ Yojson.Basic.to_string op))
    (to_list (field "ops" req));
  if inf then Loggers.flush_buffer l f;
  Format.pp_print_flush f ();
  `Assoc [ "buf", `String (esc_bytes (Buffer.contents b)); "outs", `List (List.rev !outs) ]

let handle req =
  match field "cmd" req with
  | `String "graph" -> handle_graph req
  | `String "loggers" -> handle_loggers (to_str (field "dir" req)) (to_list (field "ops" req))
  | `String "exn" -> handle_exn req
  | `String "errors" -> handle_errors (to_list (field "ops" req))
  | `String "profiling" -> handle_profiling (to_list (field "ops" req))
  | _ -> failwith "unknown cmd"

(* [oracle_infra.exe stdio SCRIPT]: run a script of writes on the
   standard formatters/channels (stdout and stderr usually redirected to
   the same file: the interleaving shows the flushes), then exit *)
let run_stdio_script file =
  let ic = open_in_bin file in
  let ops = to_list (Yojson.Basic.from_channel ic) in
  close_in ic;
  let code = ref None in
  List.iter
    (fun op ->
      match to_list op with
      | [ `String "out"; `String fmt; `List args ] ->
        apply_args (Obj.repr (Format.printf (format_of_string_dyn fmt))) (List.map arg_of_json args)
      | [ `String "err"; `String fmt; `List args ] ->
        apply_args (Obj.repr (Format.eprintf (format_of_string_dyn fmt))) (List.map arg_of_json args)
      | [ `String "print_string"; `String s ] -> print_string s
      | [ `String "prerr_string"; `String s ] -> prerr_string s
      | [ `String "big"; n ] -> print_string (String.make (to_int n) 'x')
      | [ `String "bigerr"; n ] -> prerr_string (String.make (to_int n) 'y')
      | [ `String "flush_out" ] -> flush stdout
      | [ `String "flush_err" ] -> flush stderr
      | [ `String "logger"; `Bool err; `String s ] ->
        let l =
          Loggers.open_logger_from_formatter
            (if err then Format.err_formatter else Format.std_formatter)
        in
        Loggers.fprintf l "%s" s;
        Loggers.print_newline l
      | [ `String "chan_fmt"; `String s ] ->
        let f = Format.formatter_of_out_channel stdout in
        Format.fprintf f "%s@?" s
      | [ `String "exit"; n ] -> code := Some (to_int n)
      | _ -> failwith "stdio op")
    ops;
  match !code with Some c -> exit c | None -> ()

let () =
  if Array.length Sys.argv > 2 && Sys.argv.(1) = "stdio" then (
    run_stdio_script Sys.argv.(2);
    exit 0)

let () =
  try
    while true do
      let line = input_line stdin in
      let resp =
        try handle (Yojson.Basic.from_string line)
        with e -> `Assoc [ "error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string resp);
      print_newline ()
    done
  with End_of_file -> ()
