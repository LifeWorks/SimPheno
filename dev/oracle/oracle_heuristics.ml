(* Phase 7 oracle: Propagation_heuristics + Generic_branch_and_cut_solver
   (docs/rust-rewrite/PLAN.md, Layer 3).

   One JSON request per line on stdin, one JSON answer per line on stdout.

   {"cmd":"compress", "trace": FILE, "dir": DIR, "steps": [STEP, ...],
    "mode": "weak"|"strong", "all": BOOL, "n_story": N, "n_branch": N}

   FILE gives the model (Trace.fold_trace_file); STEP are Trace.string_of_step
   strings or Trace.step_to_yojson values (read with Trace.step_of_string), the input of the compression
   (e.g. the output of oracle_kastor's cut/remove_pseudo_inverse). The
   parameter is built as in oracle_kastor (KaSim mode, output files in DIR),
   then set to the weak/strong mode (and all stories per observable if
   "all"). Priority.n_story/n_branch are set to the given values (default 1)
   before each of the two runs:
   - "utilities": Utilities.weakly_compress / strongly_compress on
     [trace_of_pretrace steps]: the resulting traces (pretraces), the bytes
     written on stdout/stderr, the error log, the final n_branch;
   - "raw": the solver stack directly (S.PH.B.import, S.PH.forced_events,
     S.compress): "failed", every story found as [[STEP, SIDE_EFFECT], ...]
     with SIDE_EFFECT = [[agent_id, agent_name, site], ...], the final
     n_branch, the error log, and the propagation counters (the lines of
     StoryStats.dump_complete_log without the times).
   - "extras": S.sub, S.PH.forced_events (the events of every hit), then
     on the first hit S.detect_independent_events, S.translate (of the kept
     events + 1), S.filter, S.clean (the numbers of unresolved events).
   Exceptions: {"exn": Printexc.to_string e} in place of a run. *)

module U = Utilities
module S = U.S
module H = S.PH.B.PB.CI.Po.K.H

let capture f =
  let () = Format.pp_print_flush Format.std_formatter () in
  let () = Format.pp_print_flush Format.err_formatter () in
  let () = flush stdout and () = flush stderr in
  let tmp_out = Filename.temp_file "oracle_heur" ".out" in
  let tmp_err = Filename.temp_file "oracle_heur" ".err" in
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

let steps_json l = `List (List.map Trace.step_to_yojson l)

let side_effect_json l =
  `List (List.map (fun ((id, name), site) -> `List [ `Int id; `Int name; `Int site ]) l)

let counters parameter log_info =
  let buf = Buffer.create 1000 in
  let fmt = Format.formatter_of_buffer buf in
  let logger = Loggers.open_logger_from_formatter fmt in
  let kasa = H.get_kasa_parameters parameter in
  let kasa = { kasa with Remanent_parameters_sig.compression_status = logger } in
  let () = StoryProfiling.StoryStats.dump_complete_log kasa log_info in
  let () = Format.pp_print_flush fmt () in
  let lines = String.split_on_char '\n' (Buffer.contents buf) in
  `List
    (List.filter_map
       (fun s ->
         if
           String.length s >= 4
           && (String.sub s 0 4 = "Ella" || String.sub s 0 4 = "Stor")
         then None
         else Some (`String s))
       lines)

let compress req =
  let field = Yojson.Basic.Util.member in
  let to_bool_d d j = match j with `Bool b -> b | _ -> d in
  let to_int_d d j = match j with `Int b -> b | _ -> d in
  let file = Yojson.Basic.Util.to_string (field "trace" req) in
  let dir = Yojson.Basic.Util.to_string (field "dir" req) in
  let () = Kappa_files.set_dir dir in
  let () = Parameter.time_independent := true in
  let n_story = to_int_d 1 (field "n_story" req) in
  let n_branch = to_int_d 1 (field "n_branch" req) in
  let weak = Yojson.Basic.Util.to_string (field "mode" req) = "weak" in
  let all = to_bool_d false (field "all" req) in
  let parameter =
    H.build_parameter ~called_from:Remanent_parameters_sig.KaSim
      ?send_message:None ~none:true ~weak:true ~strong:true ()
  in
  let parameter = H.set_log_step parameter true in
  let parameter = H.set_debugging_mode parameter false in
  let parameter = H.do_not_bound_itterations parameter in
  let parameter = H.use_bucket_sort parameter in
  let parameter = H.set_compression_none parameter in
  let parameter = if all then H.set_all_stories_per_obs parameter else parameter in
  let env, _ =
    Trace.fold_trace_file (fun _env () _ -> ()) (fun _ -> ()) file
  in
  let steps =
    List.map
      (function
        | `String s -> Trace.step_of_string s
        | j -> Trace.step_of_string (Yojson.Basic.to_string j))
      (Yojson.Basic.Util.to_list (field "steps" req))
  in
  let handler = H.init_handler env in
  let reset () =
    Priority.n_story := n_story;
    Priority.n_branch := n_branch
  in
  (* utilities *)
  let () = reset () in
  let r, out, err =
    capture (fun () ->
        let log_info = StoryProfiling.StoryStats.init_log_info () in
        let trace = U.trace_of_pretrace steps in
        if weak then
          U.weakly_compress parameter handler log_info U.error_init trace
        else
          U.strongly_compress parameter handler log_info U.error_init trace)
  in
  let utilities =
    match r with
    | Ok (error, _log_info, traces) ->
      `Assoc
        [
          ( "traces",
            `List
              (List.map
                 (fun t -> steps_json (U.get_pretrace_of_trace t))
                 traces) );
          "out", `String out;
          "err", `String err;
          "errors", Exception_without_parameter.to_json error;
          "n_branch", `Int !Priority.n_branch;
        ]
    | Error e ->
      `Assoc
        [
          "exn", `String (Printexc.to_string e);
          "out", `String out;
          "err", `String err;
        ]
  in
  (* raw *)
  let () = reset () in
  let parameter =
    if weak then H.set_compression_weak parameter
    else H.set_compression_strong parameter
  in
  let r, out, err =
    capture (fun () ->
        let log_info = StoryProfiling.StoryStats.init_log_info () in
        let error = U.error_init in
        let error, log_info, blackboard =
          S.PH.B.import parameter handler log_info error steps
        in
        let error, log_info, list =
          S.PH.forced_events parameter handler log_info error blackboard
        in
        let list_order =
          match list with (list_order, _, _) :: _ -> list_order | _ -> []
        in
        let error, log_info, (_blackboard, output, list) =
          S.compress parameter handler log_info error blackboard list_order
        in
        error, log_info, output, list)
  in
  let raw =
    match r with
    | Ok (error, log_info, output, list) ->
      `Assoc
        [
          "failed", `Bool (S.PH.B.is_failed output);
          ( "stories",
            `List
              (List.map
                 (fun story ->
                   `List
                     (List.map
                        (fun (s, se) ->
                          `List [ Trace.step_to_yojson s; side_effect_json se ])
                        story))
                 list) );
          "out", `String out;
          "err", `String err;
          "errors", Exception_without_parameter.to_json error;
          "n_branch", `Int !Priority.n_branch;
          "counters", counters parameter log_info;
        ]
    | Error e ->
      `Assoc
        [
          "exn", `String (Printexc.to_string e);
          "out", `String out;
          "err", `String err;
        ]
  in
  (* extras *)
  let () = reset () in
  let r, out, err =
    capture (fun () ->
        let ints l =
          `List (List.map (fun i -> `Int (S.PH.B.PB.int_of_step_id i)) l)
        in
        let log_info = StoryProfiling.StoryStats.init_log_info () in
        let error = U.error_init in
        let error, log_info, bb = S.sub parameter handler log_info error steps in
        let n0 = S.PH.B.get_n_unresolved_events bb in
        let error, log_info, list =
          S.PH.forced_events parameter handler log_info error bb
        in
        let hits = List.map (fun (_, l, _) -> ints l) list in
        match list with
        | [] -> `Assoc [ "n0", `Int n0; "hits", `List hits ]
        | (_, l, _) :: _ ->
          let error, log_info, keep =
            S.detect_independent_events parameter handler log_info error bb l
          in
          let error, log_info, (steps', result) =
            S.translate parameter handler log_info error bb
              (List.map S.PH.B.PB.inc_step_id keep)
          in
          let error, log_info, bb2 =
            S.filter parameter handler log_info error bb keep
          in
          let n2 = S.PH.B.get_n_unresolved_events bb2 in
          let error, _log_info, bb3 = S.clean parameter handler log_info error bb2 in
          let n3 = S.PH.B.get_n_unresolved_events bb3 in
          `Assoc
            [
              "n0", `Int n0;
              "hits", `List hits;
              "keep", ints keep;
              "translated", steps_json steps';
              ( "result",
                `List
                  (List.map
                     (fun (s, se) ->
                       `List [ Trace.step_to_yojson s; side_effect_json se ])
                     result) );
              "n2", `Int n2;
              "n3", `Int n3;
              "errors", Exception_without_parameter.to_json error;
            ])
  in
  let extras =
    match r with
    | Ok j -> `Assoc [ "r", j; "out", `String out; "err", `String err ]
    | Error e ->
      `Assoc
        [
          "exn", `String (Printexc.to_string e);
          "out", `String out;
          "err", `String err;
        ]
  in
  `Assoc [ "utilities", utilities; "raw", raw; "extras", extras ]

let () =
  try
    while true do
      let line = input_line stdin in
      let answer =
        try
          let req = Yojson.Basic.from_string line in
          match Yojson.Basic.Util.member "cmd" req with
          | `String "compress" -> compress req
          | _ -> `Assoc [ "error", `String "unknown cmd" ]
        with e -> `Assoc [ "error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string answer);
      print_newline ()
    done
  with End_of_file -> ()
