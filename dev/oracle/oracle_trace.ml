(* Phase 7 oracle: Trace (core/simulation/trace.ml) and Model.of_yojson
   (docs/rust-rewrite/PLAN.md, Layer 2). One JSON request per line on
   stdin, one JSON answer per line on stdout.

   {"cmd":"compile", "syntax": 3|4, "files": [KA...], "out": FILE}
     compiles the model (parse, LKappa_compiler, Eval.compile) and writes
     Model.to_yojson to FILE. Answer {"ok": true} or {"exn": TEXT}.

   {"cmd":"model", "file": FILE}
     Yojson.Basic.from_file FILE, Model.of_yojson, then Model.to_yojson and
     the printers stories use: Model.print_rule ~noCounters:false ~env for
     every elementary rule, Model.print_ast_rule for 0..#ast_rules,
     Model.print_agent for every agent type. Answer
     {"to_yojson": S, "rules": [P...], "ast_rules": [P...], "agents": [P...]}
     or an error ERR. A printer result P is {"out": S} or
     {"out": PARTIAL, "exn": TEXT}.

   {"cmd":"trace", "file": FILE, "full": BOOL}
     Trace.fold_trace_file (fun _ l s -> s :: l) (fun _ -> []) FILE. Answer
     {"model": Model.to_yojson, "steps": [STEP...]} or an error ERR. STEP is
     {"json": step_to_yojson} and, with "full", "write" (string_of_step),
     "print" / "print_compact" / "print_noenv" / "label" / "label_noenv"
     (printer results P), "kind" (print_event_kind ~env, ~noenv and
     print_event_kind_dot_annot of the step's event kind, if any), "acc"
     (the accessors' results as JSON).

   {"cmd":"count", "file": FILE}
     reading time of fold_trace_file (counting, then keeping the steps).

   ERR = {"exn": Printexc.to_string e} plus, for a
   Yojson.Basic.Util.Type_error (s, x), "type_error": [s, Yojson.Basic.to_string x]
   (KaStor prints those as `Json error: "s" in x`). *)

let field = Yojson.Basic.Util.member
let to_int = Yojson.Basic.Util.to_int
let to_string = Yojson.Basic.Util.to_string

let err_json e =
  let base = [ "exn", `String (Printexc.to_string e) ] in
  match e with
  | Yojson.Basic.Util.Type_error (s, x) ->
    `Assoc (base @ [ "type_error", `List [ `String s; `String (Yojson.Basic.to_string x) ] ])
  | _ -> `Assoc base

(* a printer's output, partial when it raises *)
let pr (p : Format.formatter -> unit) =
  let b = Buffer.create 64 in
  let f = Format.formatter_of_buffer b in
  match p f with
  | () ->
    Format.pp_print_flush f ();
    `Assoc [ "out", `String (Buffer.contents b) ]
  | exception e ->
    Format.pp_print_flush f ();
    `Assoc [ "out", `String (Buffer.contents b); "exn", `String (Printexc.to_string e) ]

let compile_env v4 files =
  let ast =
    List.fold_left
      (fun compil file ->
        let ic = open_in_bin file in
        let lexbuf = Lexing.from_channel ic in
        lexbuf.Lexing.lex_curr_p <- { lexbuf.Lexing.lex_curr_p with Lexing.pos_fname = file };
        let compil = { compil with Ast.filenames = file :: compil.Ast.filenames } in
        let out =
          if v4 then (
            let out, err = Klexer4.model lexbuf in
            (match err with e :: _ -> raise (ExceptionDefn.Syntax_Error e) | [] -> ());
            Cst.append_to_ast_compil out compil
          ) else
            KappaParser.start_rule KappaLexer.token lexbuf compil
        in
        close_in ic;
        out)
      Ast.empty_compil files
  in
  let syntax_version = if v4 then Ast.V4 else Ast.V3 in
  let _conf = Configuration.parse ast.Ast.configurations in
  let warning ~pos:_ _ = () in
  let d = LKappa_compiler.compil_of_ast ~warning ~debug_mode:false ~syntax_version ~var_overwrite:[] ast in
  let env, _, _ =
    Eval.compile ~outputs:(fun _ -> ()) ~pause:(fun f -> f ()) ~return:(fun x -> x) ~debug_mode:false
      ~sharing:Pattern.Compatible_patterns ~compile_mode_on:false d.LKappa_compiler.agents_sig
      d.LKappa_compiler.counters_info d.LKappa_compiler.token_names d.LKappa_compiler.contact_map
      d.LKappa_compiler.result
  in
  env

let ints l = `List (List.map (fun i -> `Int i) l)

let quark (a, s) = `List [ Agent.to_json a; `Int s ]

let bstate = function
  | Instantiation.ANY -> `List [ `Int 0 ]
  | Instantiation.FREE -> `List [ `Int 1 ]
  | Instantiation.BOUND -> `List [ `Int 2 ]
  | Instantiation.BOUND_TYPE (t, s) -> `List [ `Int 3; `List [ `Int t; `Int s ] ]
  | Instantiation.BOUND_to q -> `List [ `Int 4; quark q ]

let accessors s =
  let actions, side = Trace.actions_of_step s in
  `List
    [
      `Bool (Trace.step_is_obs s);
      `Bool (Trace.step_is_init s);
      `Bool (Trace.step_is_subs s);
      `Bool (Trace.step_is_rule s);
      `Bool (Trace.step_is_pert s);
      `Bool (Trace.has_creation_of_step s);
      ints (Trace.creation_of_step s);
      `List (List.map (Instantiation.test_to_json Agent.to_json) (Trace.tests_of_step s));
      `List (List.map (Instantiation.action_to_json Agent.to_json) actions);
      `List
        (List.map
           (fun (q, b) ->
             `List
               [
                 quark q;
                 bstate b;
               ])
           side);
      `List (List.map quark (Trace.side_effects_of_step s));
      (match Trace.simulation_info_of_step s with
      | None -> `Null
      | Some i -> Trace.Simulation_info.to_json (fun () -> `Null) i);
    ]

let kind_of_step = function
  | Trace.Rule (r, _, _) -> Some (Trace.RULE r)
  | Trace.Pert (p, _, _) -> Some (Trace.PERT p)
  | Trace.Init a ->
    Some (Trace.INIT (Trace.creation_of_actions snd a))
  | Trace.Obs _ | Trace.Subs _ | Trace.Dummy _ -> None

let step_json ~full env s =
  let base = [ "json", `String (Yojson.Basic.to_string (Trace.step_to_yojson s)) ] in
  if not full then
    `Assoc base
  else
    `Assoc
      (base
      @ [
          "write", `String (Trace.string_of_step s);
          "print", pr (fun f -> Trace.print_step ~env f s);
          "print_compact", pr (fun f -> Trace.print_step ~compact:true ~env f s);
          "print_noenv", pr (fun f -> Trace.print_step f s);
          "label", pr (fun f -> Trace.print_label_of_step ~env f s);
          "label_noenv", pr (fun f -> Trace.print_label_of_step f s);
          ( "kind",
            match kind_of_step s with
            | None -> `Null
            | Some k ->
              `List
                [
                  pr (fun f -> Trace.print_event_kind ~env f k);
                  pr (fun f -> Trace.print_event_kind f k);
                  pr (fun f -> Trace.print_event_kind_dot_annot env f k);
                ] );
          "acc", accessors s;
        ])

let handle req =
  match field "cmd" req with
  | `String "compile" ->
    (try
       let v4 = to_int (field "syntax" req) = 4 in
       let files = List.map to_string (Yojson.Basic.Util.to_list (field "files" req)) in
       let env = compile_env v4 files in
       let oc = open_out_bin (to_string (field "out" req)) in
       Yojson.Basic.to_channel oc (Model.to_yojson env);
       close_out oc;
       `Assoc [ "ok", `Bool true ]
     with e -> err_json e)
  | `String "model" ->
    (match Model.of_yojson (Yojson.Basic.from_file (to_string (field "file" req))) with
    | env ->
      let nb_rules = Model.nb_rules env in
      let nb_ast = Model.nb_syntactic_rules env in
      let nb_agents = Signature.size (Model.signatures env) in
      `Assoc
        [
          "to_yojson", `String (Yojson.Basic.to_string (Model.to_yojson env));
          ( "rules",
            `List (List.init nb_rules (fun i -> pr (fun f -> Model.print_rule ~noCounters:false ~env f i))) );
          ( "ast_rules",
            `List
              (List.init (nb_ast + 1) (fun i -> pr (fun f -> Model.print_ast_rule ~noCounters:false ~env f i)))
          );
          "agents", `List (List.init nb_agents (fun i -> pr (fun f -> Model.print_agent ~env f i)));
        ]
    | exception e -> err_json e)
  | `String "trace" ->
    let full = match field "full" req with `Bool b -> b | _ -> false in
    (match
       Trace.fold_trace_file (fun _ l s -> s :: l) (fun _ -> []) (to_string (field "file" req))
     with
    | env, steps ->
      `Assoc
        [
          "model", `String (Yojson.Basic.to_string (Model.to_yojson env));
          "steps", `List (List.rev_map (step_json ~full env) steps);
        ]
    | exception e -> err_json e)
  | `String "count" ->
    (* reading speed: fold_trace_file counting the steps, then keeping them *)
    let file = to_string (field "file" req) in
    let t0 = Unix.gettimeofday () in
    let _, n = Trace.fold_trace_file (fun _ n _ -> n + 1) (fun _ -> 0) file in
    let t1 = Unix.gettimeofday () in
    let _, l = Trace.fold_trace_file (fun _ l s -> s :: l) (fun _ -> []) file in
    let t2 = Unix.gettimeofday () in
    `Assoc [ "n", `Int n; "kept", `Int (List.length l); "count_s", `Float (t1 -. t0); "keep_s", `Float (t2 -. t1) ]
  | _ -> failwith "unknown cmd"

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
