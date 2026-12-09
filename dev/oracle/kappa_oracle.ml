(* Differential-testing oracle. Protocol: see docs/rust-rewrite/ORACLE.md *)

let fbits f = `String (Printf.sprintf "%016Lx" (Int64.bits_of_float f))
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
