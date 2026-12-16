(* Phase 7 oracle: KaStor pipeline stages (docs/rust-rewrite/PLAN.md, Layer 3).

   One JSON request per line on stdin, one JSON answer per line on stdout.

   {"cmd":"pipeline", "trace": FILE, "dir": DIR, "time_independent": BOOL,
    "none": B, "weak": B, "strong": B,      (compression modes of the parameter)
    "ops": [OP, ...]}

   loads FILE (Trace.fold_trace_file), makes the KaSim-mode parameter (output
   files under DIR, which must exist), starts from the single trace
   [Utilities.trace_of_pretrace steps] and applies each OP to every current
   trace (results are concatenated). OPs:
     "remove_after_last_obs" "split_init" "make_unambiguous" "cut"
     "fill_siphon" "remove_pseudo_inverse"     (trace -> trace)
     "weak" "strong"                            (trace -> trace list)
     "obs_prefixes"   (musical notation of the trace, observable hits, and the
                       causal prefix of each hit, as compression_main does
                       after make_unambiguous)
   The parameter is set as compress_and_print sets it (log_step, no debug,
   no iteration bound, bucket sort, set_compression_none).
     ["pick", I]      (keep the I-th current trace only)
     "canonical"      (no change; the answer has "cmp": the signs of
                       compare_canonical_form for every pair i<j)
   Answer: {"steps": [ {"op": OP, "traces": [{"size": N, "steps": [STEP,...]}],
                        "out": STDOUT, "err": STDERR, ("cmp": [...])}, ...],
            "errors": Exception.to_json}
   or {"exn": Printexc.to_string e, "steps": [...]} when an op raises. STDOUT and
   STDERR are what the op wrote on fds 1 and 2 (Format.std/err_formatter
   flushed after the op). *)

module U = Utilities
module H = U.S.PH.B.PB.CI.Po.K.H

let capture f =
  let () = Format.pp_print_flush Format.std_formatter () in
  let () = Format.pp_print_flush Format.err_formatter () in
  let () = flush stdout and () = flush stderr in
  let tmp_out = Filename.temp_file "oracle_kastor" ".out" in
  let tmp_err = Filename.temp_file "oracle_kastor" ".err" in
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

let trace_json t =
  let pre = U.get_pretrace_of_trace t in
  `Assoc
    [
      "size", `Int (U.size_of_pretrace t);
      "steps", `List (List.map Trace.step_to_yojson pre);
    ]

let pipeline req =
  let field = Yojson.Basic.Util.member in
  let to_bool_d d j = match j with `Bool b -> b | _ -> d in
  let file = Yojson.Basic.Util.to_string (field "trace" req) in
  let dir = Yojson.Basic.Util.to_string (field "dir" req) in
  let () = Kappa_files.set_dir dir in
  let () =
    Parameter.time_independent := to_bool_d true (field "time_independent" req)
  in
  let none = to_bool_d true (field "none" req) in
  let weak = to_bool_d true (field "weak" req) in
  let strong = to_bool_d true (field "strong" req) in
  let parameter =
    H.build_parameter
      ~called_from:Remanent_parameters_sig.KaSim ?send_message:None ~none
      ~weak ~strong ()
  in
  let parameter = H.set_log_step parameter true in
  let parameter = H.set_debugging_mode parameter false in
  let parameter = H.do_not_bound_itterations parameter in
  let parameter = H.use_bucket_sort parameter in
  let parameter = H.set_compression_none parameter in
  let env, steps =
    Trace.fold_trace_file (fun _env steps step -> step :: steps) (fun _ -> []) file
  in
  let steps = List.rev steps in
  let handler = H.init_handler env in
  let error = ref U.error_init in
  let log_info = ref (StoryProfiling.StoryStats.init_log_info ()) in
  let current = ref [ U.trace_of_pretrace steps ] in
  let lift1 f =
    current :=
      List.map
        (fun t ->
          let e, l, t = f parameter handler !log_info !error t in
          error := e;
          log_info := l;
          t)
        !current
  in
  let liftn f =
    current :=
      List.concat_map
        (fun t ->
          let e, l, ts = f parameter handler !log_info !error t in
          error := e;
          log_info := l;
          ts)
        !current
  in
  let obs_prefixes parameter handler log_info error trace =
    let error, log_info, blackboard =
      U.convert_trace_into_musical_notation parameter handler log_info error
        trace
    in
    let error, log_info, list =
      U.extract_observable_hits_from_musical_notation parameter handler
        log_info error blackboard
    in
    let grid = U.convert_trace_into_grid trace handler in
    let error, log_info, enriched_grid =
      U.enrich_grid_with_transitive_past_of_each_node_without_a_progress_bar
        parameter handler log_info error grid
    in
    let error, log_info, l =
      List.fold_left
        (fun (error, log_info, acc) hit ->
          let error, log_info, t =
            U.causal_prefix_of_an_observable_hit parameter handler log_info
              error "oracle" blackboard enriched_grid hit
          in
          error, log_info, t :: acc)
        (error, log_info, []) (List.rev list)
    in
    error, log_info, List.rev l
  in
  let results = ref [] in
  let run_op op =
    let name, extra =
      match op with
      | `String s -> s, []
      | `List (`String s :: l) -> s, l
      | _ -> failwith "bad op"
    in
    let cmp = ref None in
    let r, out, err =
      capture (fun () ->
          match name, extra with
          | "remove_after_last_obs", _ ->
            lift1 (fun p h l e t -> U.remove_events_after_last_obs p h l e t)
          | "split_init", _ -> lift1 (fun p h l e t -> U.split_init p h l e t)
          | "make_unambiguous", _ ->
            lift1 (fun p h l e t -> U.make_unambiguous p h l e t)
          | "cut", _ -> lift1 (fun p h l e t -> U.cut p h l e t)
          | "fill_siphon", _ -> lift1 (fun p h l e t -> U.fill_siphon p h l e t)
          | "remove_pseudo_inverse", _ ->
            lift1 (fun p h l e t -> U.remove_pseudo_inverse_events p h l e t)
          | "weak", _ -> liftn (fun p h l e t -> U.weakly_compress p h l e t)
          | "strong", _ -> liftn (fun p h l e t -> U.strongly_compress p h l e t)
          | "obs_prefixes", _ -> liftn obs_prefixes
          | "pick", [ `Int i ] -> current := [ List.nth !current i ]
          | "canonical", _ ->
            let forms =
              List.map
                (fun t ->
                  let e, l, c =
                    U.compute_canonical_form parameter handler !log_info !error t
                  in
                  error := e;
                  log_info := l;
                  c)
                !current
            in
            let a = Array.of_list forms in
            let n = Array.length a in
            let l = ref [] in
            for i = 0 to n - 1 do
              for j = i + 1 to n - 1 do
                l := `Int (compare (U.compare_canonical_form a.(i) a.(j)) 0) :: !l
              done
            done;
            cmp := Some (`List (List.rev !l))
          | _ -> failwith ("unknown op " ^ name))
    in
    let entry =
      [
        "op", op;
        "traces", `List (List.map trace_json !current);
        "out", `String out;
        "err", `String err;
      ]
      @ match !cmp with None -> [] | Some c -> [ "cmp", c ]
    in
    results := `Assoc entry :: !results;
    r
  in
  let ops = Yojson.Basic.Util.to_list (field "ops" req) in
  let rec go = function
    | [] -> None
    | op :: q -> (
      match run_op op with Ok () -> go q | Error e -> Some e)
  in
  match go ops with
  | None ->
    `Assoc
      [ "steps", `List (List.rev !results); "errors", Exception_without_parameter.to_json !error ]
  | Some e ->
    `Assoc
      [ "exn", `String (Printexc.to_string e); "steps", `List (List.rev !results) ]

let () =
  try
    while true do
      let line = input_line stdin in
      let answer =
        try
          let req = Yojson.Basic.from_string line in
          match Yojson.Basic.Util.member "cmd" req with
          | `String "pipeline" -> pipeline req
          | _ -> `Assoc [ "error", `String "unknown cmd" ]
        with e -> `Assoc [ "error", `String (Printexc.to_string e) ]
      in
      print_string (Yojson.Basic.to_string answer);
      print_newline ()
    done
  with End_of_file -> ()
