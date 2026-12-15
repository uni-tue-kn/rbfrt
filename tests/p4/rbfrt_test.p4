#include <core.p4>
#if __TARGET_TOFINO__ == 2
#include <t2na.p4>
#else
#include <tna.p4>
#endif

// The EtherType selects a single table. The first four payload bytes are the key.
header test_header_t {
    bit<48> dst;
    bit<48> src;
    bit<16> kind;
    bit<32> value;
}
struct headers_t { test_header_t test; }
struct metadata_t {}
struct event_t { bit<32> value; }

parser IngressParser(packet_in pkt, out headers_t hdr, out metadata_t md,
                     out ingress_intrinsic_metadata_t ig) {
    state start {
        pkt.extract(ig);
        pkt.advance(PORT_METADATA_SIZE);
        pkt.extract(hdr.test);
        transition accept;
    }
}

control ingress(inout headers_t hdr, inout metadata_t md,
                in ingress_intrinsic_metadata_t ig,
                in ingress_intrinsic_metadata_from_parser_t parser_md,
                inout ingress_intrinsic_metadata_for_deparser_t dp,
                inout ingress_intrinsic_metadata_for_tm_t tm) {
    action do_forward(PortId_t e_port) { tm.ucast_egress_port = e_port; }
    action drop() { dp.drop_ctl = 1; }

    table exact_forward {
        key = { hdr.test.value: exact; }
        actions = { do_forward; drop; }
        size = 8192;
        default_action = drop();
    }
    table lpm_forward {
        key = { hdr.test.value: lpm; }
        actions = { do_forward; drop; }
        size = 512;
        default_action = drop();
    }
    table ternary_forward {
        key = { hdr.test.value: ternary; }
        actions = { do_forward; drop; }
        size = 256;
        default_action = drop();
    }
    table range_forward {
        key = { hdr.test.value[15:0]: range @name("value"); }
        actions = { do_forward; drop; }
        size = 64;
        default_action = drop();
    }
    Register<bit<32>, bit<16>>(4096, 0) packets;
    RegisterAction<bit<32>, bit<16>, void>(packets) count = {
        void apply(inout bit<32> v) { v = v + 1; }
    };
    apply {
        count.execute((bit<16>) hdr.test.value[11:0]);
        if (hdr.test.kind == 0x88b5) { dp.digest_type = 1; }
        if (hdr.test.kind == 0x88b5) { exact_forward.apply(); }
        else if (hdr.test.kind == 0x88b6) { lpm_forward.apply(); }
        else if (hdr.test.kind == 0x88b7) { ternary_forward.apply(); }
        else { range_forward.apply(); }
    }
}

control IngressDeparser(packet_out pkt, inout headers_t hdr, in metadata_t md,
                        in ingress_intrinsic_metadata_for_deparser_t dp) {
    Digest<event_t>() event;
    apply {
        if (dp.digest_type == 1) { event.pack({ hdr.test.value }); }
        pkt.emit(hdr);
    }
}
parser EgressParser(packet_in pkt, out headers_t hdr, out metadata_t md,
                    out egress_intrinsic_metadata_t eg) {
    state start { pkt.extract(eg); transition accept; }
}
control Egress(inout headers_t hdr, inout metadata_t md,
               in egress_intrinsic_metadata_t eg,
               in egress_intrinsic_metadata_from_parser_t parser_md,
               inout egress_intrinsic_metadata_for_deparser_t dp,
               inout egress_intrinsic_metadata_for_output_port_t output_md) {
    apply {}
}
control EgressDeparser(packet_out pkt, inout headers_t hdr, in metadata_t md,
                       in egress_intrinsic_metadata_for_deparser_t dp) {
    apply {}
}
Pipeline(IngressParser(), ingress(), IngressDeparser(),
         EgressParser(), Egress(), EgressDeparser()) pipe;
Switch(pipe) main;
