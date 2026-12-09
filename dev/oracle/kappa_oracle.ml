(* Differential-testing oracle. Protocol: see docs/rust-rewrite/ORACLE.md *)

let fbits f = `String (Printf.sprintf "%016Lx" (Int64.bits_of_float f))
(* error messages may contain partial UTF-8 bytes ("Unknown character: \xC3"):
   bytes >= 0x80 and '\\' are written as \xHH so the JSON stays UTF-8 *)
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

let to_float j =
  match j with
  | `String s -> Int64.float_of_bits (Int64.of_string ("0x" ^ s))
  | `Int i -> float_of_int i
  | `Float f -> f
  | _ -> failwith "float expected"

let seed_of j = Array.of_list (List.map to_int (Yojson.Basic.Util.to_list j))
let field = Yojson.Basic.Util.member

let random_ops rs ops =
  List.map
    (fun op ->
      match Yojson.Basic.Util.to_list op with
      | [ `String "bits" ] -> `Int (Random.State.bits rs)
      | [ `String "int"; n ] -> `Int (Random.State.int rs (to_int n))
      | [ `String "full_int"; n ] -> `Int (Random.State.full_int rs (to_int n))
      | [ `String "int64"; n ] ->
        `String
          (Int64.to_string
             (Random.State.int64 rs
                (Int64.of_string (Yojson.Basic.Util.to_string n))))
      | [ `String "float"; x ] -> fbits (Random.State.float rs (to_float x))
      | [ `String "bool" ] -> `Bool (Random.State.bool rs)
      | _ -> failwith "unknown random op")
    ops

let handle req =
  match field "cmd" req with
  | `String "random" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let res = random_ops rs (Yojson.Basic.Util.to_list (field "ops" req)) in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "random_tree" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let t = Random_tree.create (to_int (field "size" req)) in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; i; w ] ->
            Random_tree.add (to_int i) (to_float w) t;
            `Null
          | [ `String "total" ] -> fbits (Random_tree.total t)
          | [ `String "find"; i ] -> fbits (Random_tree.find (to_int i) t)
          | [ `String "random" ] ->
            (match Random_tree.random rs t with
            | i, w -> `List [ `Int i; fbits w ]
            | exception Not_found -> `String "Not_found")
          | _ -> failwith "unknown random_tree op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "intset" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let s = ref Mods.IntSet.empty in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; i ] ->
            s := Mods.IntSet.add (to_int i) !s;
            `Null
          | [ `String "remove"; i ] ->
            s := Mods.IntSet.remove (to_int i) !s;
            `Null
          | [ `String "random" ] ->
            (match Mods.IntSet.random rs !s with
            | Some x -> `Int x
            | None -> `Null)
          | [ `String "size" ] -> `Int (Mods.IntSet.size !s)
          | [ `String "elements" ] ->
            `List (List.map (fun x -> `Int x) (Mods.IntSet.elements !s))
          | _ -> failwith "unknown intset op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "intmap" ->
    (* four map slots so binary operations can be exercised *)
    let module M = Mods.IntMap in
    let m = Array.make 4 M.empty in
    (* Map.Private is not exported by setMap.mli: read the AVL node
       Node (left, key, data, right, height, size) through Obj, pre-order. *)
    let shape (t : int M.t) =
      let rec go acc o =
        if Obj.is_int o then
          acc
        else (
          let k : int = Obj.obj (Obj.field o 1) in
          let h : int = Obj.obj (Obj.field o 4) in
          go (go (`List [ `Int k; `Int h ] :: acc) (Obj.field o 0)) (Obj.field o 3)
        )
      in
      `List (List.rev (go [] (Obj.repr t)))
    in
    let opt_int = function
      | Some x -> `Int x
      | None -> `Null
    in
    let binding = function
      | Some (k, v) -> `List [ `Int k; `Int v ]
      | None -> `Null
    in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; s; k; v ] ->
            let s = to_int s in
            m.(s) <- M.add (to_int k) (to_int v) m.(s);
            `Null
          | [ `String "remove"; s; k ] ->
            let s = to_int s in
            m.(s) <- M.remove (to_int k) m.(s);
            `Null
          | [ `String "pop"; s; k ] ->
            let s = to_int s in
            let o, t = M.pop (to_int k) m.(s) in
            m.(s) <- t;
            opt_int o
          | [ `String "find"; s; k ] -> opt_int (M.find_option (to_int k) m.(to_int s))
          | [ `String "mem"; s; k ] -> `Bool (M.mem (to_int k) m.(to_int s))
          | [ `String "copy"; d; s ] ->
            m.(to_int d) <- m.(to_int s);
            `Null
          | [ `String "union"; d; a; b ] ->
            m.(to_int d) <- M.union m.(to_int a) m.(to_int b);
            `Null
          | [ `String "update"; d; a; b ] ->
            m.(to_int d) <- M.update m.(to_int a) m.(to_int b);
            `Null
          | [ `String "map2"; d; a; b ] ->
            m.(to_int d) <- M.map2 (fun x y -> ((x * 10) + y) mod 997) m.(to_int a) m.(to_int b);
            `Null
          | [ `String "merge"; d; a; b ] ->
            m.(to_int d) <- M.merge m.(to_int a) m.(to_int b);
            `Null
          | [ `String "diff"; d; a; b ] ->
            let x, y = M.diff m.(to_int a) m.(to_int b) in
            m.(to_int d) <- x;
            shape y
          | [ `String "split"; s; k ] ->
            let s = to_int s in
            let (), (l, d, r) =
              M.split_with_logs (fun () () _ _ _ -> ()) () () (to_int k) m.(s)
            in
            m.(s) <- l;
            `List [ opt_int d; shape r ]
          | [ `String "filter_one"; s; md; r ] ->
            let md = to_int md and r = to_int r in
            binding (M.filter_one (fun k v -> (k + v) mod md = r) m.(to_int s))
          | [ `String "root"; s ] -> binding (M.root m.(to_int s))
          | [ `String "min_elt"; s ] -> binding (M.min_elt m.(to_int s))
          | [ `String "max_key"; s ] -> opt_int (M.max_key m.(to_int s))
          | [ `String "size"; s ] -> `Int (M.size m.(to_int s))
          | [ `String "shape"; s ] -> shape m.(to_int s)
          | [ `String "bindings"; s ] ->
            `List (List.map (fun (k, v) -> `List [ `Int k; `Int v ]) (M.bindings m.(to_int s)))
          | _ -> failwith "unknown intmap op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "valmap" ->
    (* ValMap is abstract: dump Node (l, key, r, height, acc) through Obj *)
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let m = ref ValMap.empty in
    let shape t =
      let rec go acc o =
        if Obj.is_int o then
          acc
        else (
          let k : int = Obj.obj (Obj.field o 1) in
          let h : int = Obj.obj (Obj.field o 3) in
          let a : Int64.t = Obj.obj (Obj.field o 4) in
          go (go (`List [ `Int k; `Int h; `String (Int64.to_string a) ] :: acc) (Obj.field o 0))
            (Obj.field o 2)
        )
      in
      `List (List.rev (go [] (Obj.repr t)))
    in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; k; w ] ->
            m := ValMap.add (to_int k) (to_int w) !m;
            `Null
          | [ `String "remove"; k ] ->
            m := ValMap.remove (to_int k) !m;
            `Null
          | [ `String "mem"; k ] -> `Bool (ValMap.mem (to_int k) !m)
          | [ `String "total" ] -> `String (Int64.to_string (ValMap.total !m))
          | [ `String "shape" ] -> shape !m
          | [ `String "random" ] ->
            (match ValMap.random rs !m with
            | k -> `Int k
            | exception Invalid_argument s -> `String ("Invalid_argument " ^ s)
            | exception Not_found -> `String "Not_found")
          | _ -> failwith "unknown valmap op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "intcollection" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let c = IntCollection.create 4 in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "add"; x ] ->
            IntCollection.add (to_int x) c;
            `Null
          | [ `String "remove"; x ] ->
            IntCollection.remove (to_int x) c;
            `Null
          | [ `String "mem"; x ] -> `Bool (IntCollection.mem (to_int x) c)
          | [ `String "size" ] -> `Int (IntCollection.size c)
          | [ `String "random" ] ->
            (match IntCollection.random rs c with
            | Some x -> `Int x
            | None -> `Null)
          | [ `String "fold" ] ->
            `List (List.rev (IntCollection.fold (fun x acc -> `Int x :: acc) c []))
          | _ -> failwith "unknown intcollection op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "list_random" ->
    let rs = Random.State.make (seed_of (field "seed" req)) in
    let res =
      List.map
        (fun l ->
          let l = Yojson.Basic.Util.to_list l in
          match List_util.random rs l with
          | x -> x
          | exception Invalid_argument s -> `String ("Invalid_argument " ^ s))
        (Yojson.Basic.Util.to_list (field "lists" req))
    in
    `Assoc [ "results", `List res; "rng", `String (Lockstep.rng_fingerprint rs) ]
  | `String "printfp" ->
    (* [conv, precision, float-hex]; conv in e E f g G; or ["sof", x] *)
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "sof"; x ] -> `String (string_of_float (to_float x))
          | [ `String c; p; x ] ->
            let p = to_int p and x = to_float x in
            `String
              (match c with
              | "e" -> Printf.sprintf "%.*e" p x
              | "E" -> Printf.sprintf "%.*E" p x
              | "f" -> Printf.sprintf "%.*f" p x
              | "g" -> Printf.sprintf "%.*g" p x
              | "G" -> Printf.sprintf "%.*G" p x
              | _ -> failwith "unknown conversion")
          | _ -> failwith "unknown printfp op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "nbr" ->
    let dec = function
      | `Assoc [ ("I", i) ] -> Nbr.I (to_int i)
      | `Assoc [ ("L", `String s) ] -> Nbr.I64 (Int64.of_string s)
      | `Assoc [ ("F", f) ] -> Nbr.F (to_float f)
      | _ -> failwith "bad nbr"
    in
    let enc = function
      | Nbr.I i -> `Assoc [ "I", `Int i ]
      | Nbr.I64 l -> `Assoc [ "L", `String (Int64.to_string l) ]
      | Nbr.F f -> `Assoc [ "F", fbits f ]
    in
    let bin = function
      | "add" -> Nbr.add
      | "sub" -> Nbr.sub
      | "mult" -> Nbr.mult
      | "min" -> Nbr.min
      | "max" -> Nbr.max
      | "rem" -> Nbr.rem
      | "internal_div" -> Nbr.internal_div
      | "div" -> Nbr.of_bin_alg_op Operator.DIV
      | "pow" -> Nbr.of_bin_alg_op Operator.POW
      | _ -> raise Not_found
    in
    let un = function
      | "succ" -> Nbr.succ
      | "pred" -> Nbr.pred
      | "neg" -> Nbr.neg
      | "log" -> Nbr.of_un_alg_op Operator.LOG
      | "sqrt" -> Nbr.of_un_alg_op Operator.SQRT
      | "exp" -> Nbr.of_un_alg_op Operator.EXP
      | "sin" -> Nbr.of_un_alg_op Operator.SINUS
      | "cos" -> Nbr.of_un_alg_op Operator.COSINUS
      | "tan" -> Nbr.of_un_alg_op Operator.TAN
      | "int" -> Nbr.of_un_alg_op Operator.INT
      | _ -> raise Not_found
    in
    let res =
      List.map
        (fun op ->
          try
            match Yojson.Basic.Util.to_list op with
            | [ `String "compare"; a; b ] -> `Int (Nbr.compare (dec a) (dec b))
            | [ `String "to_float"; a ] ->
              (match Nbr.to_float (dec a) with
              | Some f -> fbits f
              | None -> `Null)
            | [ `String "to_int"; a ] -> `Int (Nbr.to_int (dec a))
            | [ `String "is_zero"; a ] -> `Bool (Nbr.is_zero (dec a))
            | [ `String "print"; a ] -> `String (Format.asprintf "%a" Nbr.print (dec a))
            | [ `String "pretty_print"; a ] ->
              `String (Format.asprintf "%a" Nbr.pretty_print (dec a))
            | [ `String "print_option"; a ] ->
              `String (Format.asprintf "%a" Nbr.print_option (dec a))
            | [ `String "to_string"; a ] -> `String (Nbr.to_string (dec a))
            | [ `String "of_string"; `String s ] -> enc (Nbr.of_string s)
            | [ `String "to_yojson"; a ] -> `String (Yojson.Basic.to_string (Nbr.to_yojson (dec a)))
            | [ `String o; a; b ] -> enc (bin o (dec a) (dec b))
            | [ `String o; a ] -> enc (un o (dec a))
            | _ -> failwith "unknown nbr op"
          with
          | (Division_by_zero | Invalid_argument _ | Failure _ | Assert_failure _) as e ->
            `Assoc [ "exn", `String (Printexc.to_string e) ])
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "hashtbl" ->
    (* (int, unit) Hashtbl.t as used for changed_connectivity *)
    let h = ref (Hashtbl.create 32) in
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String "create"; n ] ->
            h := Hashtbl.create (to_int n);
            `Null
          | [ `String "replace"; k ] ->
            Hashtbl.replace !h (to_int k) ();
            `Null
          | [ `String "length" ] -> `Int (Hashtbl.length !h)
          | [ `String "reset" ] ->
            Hashtbl.reset !h;
            `Null
          | [ `String "fold" ] ->
            `List (List.rev (Hashtbl.fold (fun k () acc -> `Int k :: acc) !h []))
          | [ `String "hash"; k ] -> `Int (Hashtbl.hash (to_int k))
          | _ -> failwith "unknown hashtbl op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
  | `String "lex" ->
    (* token stream of one file: [name, payload|null, start, end] where a
       position is [lnum, bol, cnum]; stops at EOF or at a Syntax_Error *)
    let v4 = to_int (field "syntax" req) = 4 in
    let file = Yojson.Basic.Util.to_string (field "file" req) in
    let names_const, names_block =
      if v4 then [|"EOF";"COMMA";"DOT";"OP_PAR";"CL_PAR";"OP_CUR";"CL_CUR";"OP_BRA";"CL_BRA";"AT";"SEMICOLON";"PLUS";"MINUS";"MULT";"DIV";"MOD";"MAX";"MIN";"SINUS";"COSINUS";"TAN";"POW";"ABS";"SQRT";"EXPONENT";"LOG";"OR";"AND";"NOT";"THEN";"ELSE";"DIFF";"EQUAL";"SMALLER";"GREATER";"TRUE";"FALSE";"INFINITY";"SHARP";"UNDERSCORE";"PIPE";"RAR";"LRAR";"LAR";"EMAX";"TMAX";"CPUTIME";"TIME";"EVENT";"NULL_EVENT";"COLON";"NEWLINE";"BACKSLASH";"SIGNATURE";"TOKEN";"INIT";"OBS";"PLOT";"PERT";"CONFIG";"APPLY";"DELETE";"INTRO";"SNAPSHOT";"STOP";"FLUX";"TRACK";"ASSIGN";"PRINTF";"PLOTENTRY";"SPECIES_OF";"DO";"REPEAT";"ALARM";"RUN";"LET";"GUARD_PARAM";"SHARP_OP_BRA";"IF";"CONFLICT";"WORKING_SET";"SEQUENTIAL_BOND"|], [|"INT";"FLOAT";"ID";"LABEL";"STRING";"SPACE";"COMMENT"|] else [|"EOF";"NEWLINE";"SEMICOLON";"COMMA";"DOT";"OP_PAR";"CL_PAR";"OP_CUR";"CL_CUR";"AT";"TYPE";"LAR";"CPUTIME";"EMAX";"TMAX";"PLOTENTRY";"DELETE";"INTRO";"TRACK";"DO";"SET";"REPEAT";"SPECIES_OF";"UNTIL";"LOG";"PLUS";"MULT";"MINUS";"MAX";"MIN";"DIV";"SINUS";"COSINUS";"TAN";"POW";"ABS";"MODULO";"SQRT";"EXPONENT";"INFINITY";"TIME";"EVENT";"NULL_EVENT";"PIPE";"EQUAL";"AND";"OR";"NOT";"GREATER";"SMALLER";"TRUE";"FALSE";"DIFF";"KAPPA_RAR";"KAPPA_LRAR";"KAPPA_LNK";"SIGNATURE";"INIT";"LET";"PLOT";"PERT";"OBS";"TOKEN";"CONFIG";"KAPPA_WLD";"KAPPA_SEMI";"FLUX";"ASSIGN";"PRINTF";"STOP";"SNAPSHOT";"RUN";"THEN";"ELSE";"ALARM";"APPLY"|], [|"INT";"ID";"KAPPA_MRK";"LABEL";"FLOAT";"STRING"|]
    in
    let ic = open_in_bin file in
    let lexbuf = Lexing.from_channel ic in
    let () =
      lexbuf.Lexing.lex_curr_p <- { lexbuf.Lexing.lex_curr_p with Lexing.pos_fname = file }
    in
    let pos p = `List [ `Int p.Lexing.pos_lnum; `Int p.Lexing.pos_bol; `Int p.Lexing.pos_cnum ] in
    let describe (t : Obj.t) =
      if Obj.is_int t then
        `List [ `String names_const.((Obj.obj t : int)); `Null ]
      else (
        let name = names_block.(Obj.tag t) in
        let f = Obj.field t 0 in
        let payload =
          if Obj.tag f = Obj.double_tag then
            fbits (Obj.obj f : float)
          else if Obj.is_int f then
            `Int (Obj.obj f : int)
          else
            `String (Obj.obj f : string)
        in
        `List [ `String name; payload ]
      )
    in
    let rec go acc =
      match
        if v4 then Obj.repr (Klexer4.token lexbuf) else Obj.repr (KappaLexer.token lexbuf)
      with
      | t ->
        let item =
          `List [ describe t; pos lexbuf.Lexing.lex_start_p; pos lexbuf.Lexing.lex_curr_p ]
        in
        if Obj.is_int t && (Obj.obj t : int) = 0 then
          List.rev (item :: acc), `Null
        else
          go (item :: acc)
      | exception ExceptionDefn.Syntax_Error (msg, loc) ->
        List.rev acc, `List [ `String (esc_bytes msg); `String (esc_bytes (Loc.to_string loc)) ]
      | exception Failure f -> List.rev acc, `Assoc [ "failure", `String f ]
    in
    let toks, err = go [] in
    close_in ic;
    `Assoc [ "tokens", `List toks; "lex_error", err ]
  | `String "parse" ->
    (* Klexer4.compile / KappaLexer.compile without the exit: either the
       compil JSON (plus a lossless round-trip check) or the error list *)
    let v4 = to_int (field "syntax" req) = 4 in
    let files = List.map Yojson.Basic.Util.to_string (Yojson.Basic.Util.to_list (field "files" req)) in
    let err_json l =
      `List (List.map (fun (msg, loc) -> `List [ `String (esc_bytes msg); `String (esc_bytes (Loc.to_string loc)) ]) l)
    in
    let exception Errors of (string * Loc.t) list in
    (try
       let compil =
         List.fold_left
           (fun compil file ->
             let ic = open_in_bin file in
             let lexbuf = Lexing.from_channel ic in
             let () =
               lexbuf.Lexing.lex_curr_p <- { lexbuf.Lexing.lex_curr_p with Lexing.pos_fname = file }
             in
             let compil = { compil with Ast.filenames = file :: compil.Ast.filenames } in
             let out =
               if v4 then (
                 let out, err = Klexer4.model lexbuf in
                 if err <> [] then raise (Errors err);
                 Cst.append_to_ast_compil out compil
               ) else (
                 try KappaParser.start_rule KappaLexer.token lexbuf compil
                 with ExceptionDefn.Syntax_Error e -> raise (Errors [ e ])
               )
             in
             close_in ic;
             out)
           Ast.empty_compil files
       in
       let j = Ast.compil_to_json compil in
       let back = Ast.compil_of_json (Yojson.Basic.from_string (Yojson.Basic.to_string j)) in
       `Assoc
         [
           "ok", `String (esc_bytes (Yojson.Basic.to_string j));
           "roundtrip", `Bool ({ back with Ast.volumes = compil.Ast.volumes } = compil);
         ]
     with
    | Errors l -> `Assoc [ "errors", err_json l ]
    | ExceptionDefn.Syntax_Error e -> `Assoc [ "errors", err_json [ e ] ]
    | ExceptionDefn.Internal_Error (msg, loc) ->
      `Assoc [ "internal_error", err_json [ (msg, loc) ] ])
  | `String "parse_trace" ->
    (* parse one file with Parsing.set_trace on: the engine trace goes to
       stderr (run in a fresh process); the result summarises the errors *)
    let v4 = to_int (field "syntax" req) = 4 in
    let file = Yojson.Basic.Util.to_string (field "file" req) in
    let ic = open_in_bin file in
    let lexbuf = Lexing.from_channel ic in
    let () =
      lexbuf.Lexing.lex_curr_p <- { lexbuf.Lexing.lex_curr_p with Lexing.pos_fname = file }
    in
    let _ = Parsing.set_trace true in
    let res =
      try
        if v4 then (
          let _, err = Klexer4.model lexbuf in
          `Int (List.length err)
        ) else (
          let _ = KappaParser.start_rule KappaLexer.token lexbuf Ast.empty_compil in
          `Int 0
        )
      with e -> `String (esc_bytes (Printexc.to_string e))
    in
    let _ = Parsing.set_trace false in
    close_in ic;
    `Assoc [ "result", res ]
  | `String "printf" ->
    let res =
      List.map
        (fun op ->
          match Yojson.Basic.Util.to_list op with
          | [ `String fmt; x ] ->
            let f = to_float x in
            `String
              (match fmt with
              | "%E" -> Printf.sprintf "%E" f
              | "%e" -> Printf.sprintf "%e" f
              | "%f" -> Printf.sprintf "%f" f
              | "%g" -> Printf.sprintf "%g" f
              | "%.5f" -> Printf.sprintf "%.5f" f
              | "%.17g" -> Printf.sprintf "%.17g" f
              | "string_of_float" -> string_of_float f
              | "Nbr.print" ->
                Format.asprintf "%a" Nbr.print (Nbr.F f)
              | _ -> failwith ("unknown format " ^ fmt))
          | _ -> failwith "unknown printf op")
        (Yojson.Basic.Util.to_list (field "ops" req))
    in
    `Assoc [ "results", `List res ]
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
