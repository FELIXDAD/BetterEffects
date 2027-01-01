
#[derive(Default,Clone)]
pub struct LayerTransfers;
pub struct LayerTransfer {
 pub layer: PrimPath, pub total_bytes:Option<u64>,pub received_bytes:u64,pub eta_seconds:Option<u64>,pub whole_layer:bool
}
impl LayerTransfers {pub fn set(&self,_:Vec<LayerTransfer>){}}
