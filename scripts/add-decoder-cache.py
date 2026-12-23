"""Give the equation model's decoder a key/value cache (ADR-0018).

    python scripts/add-decoder-cache.py [vendor/models/pix2text-mfr-1.5]

Reads decoder_model.onnx, which reads the whole text again for every token, and writes beside it:

  decoder_cross.onnx  run once a picture: `encoder_hidden_states` to `cross.N.key` and `cross.N.value`
  decoder_step.onnx   run once a token: `input_ids` [1, 1], `cross.*` and `past.N.key/value` to
                      `logits` and `present.N.key/value`, which are the next token's `past`

The nodes and weights are the original's; no weight is in both files. Needs the `onnx` package
(1.24.0 was used), which the program itself does not.
"""
import hashlib
import sys
from pathlib import Path

import onnx
from onnx import TensorProto, helper, numpy_helper

ORIGINAL = "917deb98e91a0453c5f234f58a0f32f9fb037de8527c7eb4ed394daf9e692f2a"
LAYERS, HEADS, HEAD_SIZE, ENCODER_SIZE, WORDS = 6, 8, 32, 384, 1868
TOP = "/decoder/decoder/"
FLOAT, INT64 = TensorProto.FLOAT, TensorProto.INT64


def rewire(nodes, reader, old, new):
    """Makes the node called `reader` take `new` where it took `old`."""
    node = next(n for n in nodes if n.name == reader)
    places = [i for i, name in enumerate(node.input) if name == old]
    assert len(places) == 1, f"{reader} does not read {old} once"
    node.input[places[0]] = new


def save(path, nodes, weights, inputs, outputs, model):
    """Writes the part of the graph that `outputs` need. Returns the names of its weights."""
    wanted, kept = {o.name for o in outputs}, []
    for node in reversed(nodes):  # They are in the order they run.
        if wanted & set(node.output):
            kept.append(node)
            wanted |= set(node.input)
    kept.reverse()
    used = [w for w in weights if w.name in wanted]
    made = {o for n in kept for o in n.output} | {w.name for w in used} | {i.name for i in inputs}
    assert wanted - {""} <= made, f"nothing makes {wanted - made}"
    assert all(i.name in wanted for i in inputs), "an input nobody reads"
    graph = helper.make_graph(kept, path.stem, inputs, outputs, used)
    new = helper.make_model(graph, opset_imports=model.opset_import, ir_version=model.ir_version)
    onnx.checker.check_model(new, full_check=True)
    path.write_bytes(new.SerializeToString(deterministic=True))
    print(f"{path.name}: {path.stat().st_size} bytes, SHA-256 {hashlib.sha256(path.read_bytes()).hexdigest()}")
    return {w.name for w in used}


def main():
    folder = Path(sys.argv[1] if len(sys.argv) > 1 else "vendor/models/pix2text-mfr-1.5")
    data = (folder / "decoder_model.onnx").read_bytes()
    if hashlib.sha256(data).hexdigest() != ORIGINAL:
        sys.exit("decoder_model.onnx is not the file this was written for")
    model = onnx.load_from_string(data)
    nodes, weights = list(model.graph.node), list(model.graph.initializer)
    floats = {w.name for w in weights}

    value = helper.make_tensor_value_info
    past, present, cross, extra = [], [], [], []
    for n in range(LAYERS):
        own, other = f"{TOP}layers.{n}/self_attn/", f"{TOP}layers.{n}/encoder_attn/"
        # Self-attention: the keys and values of the tokens before go in front of the new one's.
        for kind, made, readers in (
            ("key", "Reshape_4", ("Shape_3", "Transpose_3")),
            ("value", "Reshape_5", ("MatMul_1",)),
        ):
            for reader in readers:
                rewire(nodes, own + reader, f"{own}{made}_output_0", f"present.{n}.{kind}")
            joined = [f"past.{n}.{kind}", f"{own}{made}_output_0"]
            extra.append((own + made, helper.make_node("Concat", joined, [f"present.{n}.{kind}"], axis=1)))
            past.append(value(f"past.{n}.{kind}", FLOAT, [HEADS, "past", HEAD_SIZE]))
            present.append(value(f"present.{n}.{kind}", FLOAT, [HEADS, "present", HEAD_SIZE]))
        # One new token may look at everything before it: nothing is left for the mask to hide.
        rewire(nodes, own + "Reshape_7", own + "Add_output_0", own + "Reshape_6_output_0")
        # Cross-attention: the keys (already turned for the product) and values of the picture.
        for kind, made, reader, shape in (
            ("key", "Transpose_3", "MatMul", [HEADS, HEAD_SIZE, "picture"]),
            ("value", "Reshape_5", "MatMul_1", [HEADS, "picture", HEAD_SIZE]),
        ):
            rewire(nodes, other + reader, f"{other}{made}_output_0", f"cross.{n}.{kind}")
            extra.append((other + made, helper.make_node("Identity", [f"{other}{made}_output_0"], [f"cross.{n}.{kind}"])))
            cross.append(value(f"cross.{n}.{kind}", FLOAT, shape))

    # The token's place: how many came before, on top of the 2 the model starts counting from.
    places = TOP + "embed_positions/"
    offset = next(n for n in nodes if n.name == places + "Constant_7")
    assert numpy_helper.to_array(offset.attribute[0].t) == 2
    rewire(nodes, places + "Add", places + "Expand_output_0", "place")
    extra.append((places + "Expand", helper.make_node("Shape", ["past.0.key"], ["past_shape"])))
    extra.append((places + "Expand", helper.make_node("Gather", ["past_shape", "one"], ["before"], axis=0)))
    extra.append((places + "Expand", helper.make_node("Add", [places + "Expand_output_0", "before"], ["place"])))
    weights.append(helper.make_tensor("one", INT64, [], [1]))

    after = {}
    for name, node in extra:
        after.setdefault(name, []).append(node)
    nodes = [n for node in nodes for n in (node, *after.pop(node.name, []))]
    assert not after

    # Once a picture. Here the batch, 1, would come from the text, which this part does not have.
    batch = {f"{TOP}layers.{n}/encoder_attn/Gather_output_0" for n in range(LAYERS)}
    once = [n for n in nodes if not batch & set(n.output)]
    ones = [helper.make_tensor(name, INT64, [], [1]) for name in sorted(batch)]
    seen = [value("encoder_hidden_states", FLOAT, [1, "picture", ENCODER_SIZE])]
    in_cross = save(folder / "decoder_cross.onnx", once, weights + ones, seen, cross, model)

    # Once a token.
    given = {c.name for c in cross}
    step = [n for n in nodes if not given & set(n.output)]
    inputs = [value("input_ids", INT64, [1, 1]), *cross, *past]
    outputs = [value("logits", FLOAT, [1, 1, WORDS]), *present]
    in_step = save(folder / "decoder_step.onnx", step, weights, inputs, outputs, model)

    assert not in_cross & in_step & floats, "a weight is stored twice"
    assert floats <= in_cross | in_step, "a weight was lost"


main()
