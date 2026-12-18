#!/bin/sh
# From the workspace root, supply the directory containing both trusted XSDs.
set -eu
schemas=${1:?provide a local XSD directory}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
xmllint --nonet --noout --schema "$schemas/pacs.009.001.08.xsd" crates/shanraq-iso20022/fixtures/transfer.xml
cargo run --offline --locked --quiet -p shanraq-iso20022 --example exchange -- "$work/reports"
for name in settled retry conflict insufficient; do
  xmllint --nonet --noout --schema "$schemas/pacs.002.001.10.xsd" "$work/reports/$name.xml"
done
