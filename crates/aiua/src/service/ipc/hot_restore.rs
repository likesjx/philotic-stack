//! Exact local OS-principal and root-owned approval binding. No permission from JSON alone.
use super::*;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::io::Read;
use std::sync::{Mutex as StdMutex,OnceLock};
#[derive(Clone,Copy)] struct Peer { pid:u32, uid:u32 }
static PEERS:OnceLock<StdMutex<HashMap<Uuid,Peer>>>=OnceLock::new();
pub(super) struct PeerGuard(Uuid);
impl PeerGuard {
 pub(super) fn capture(id:Uuid,stream:&UnixStream)->Self {
  if let Ok(c)=stream.peer_cred(){if let Some(pid)=c.pid().and_then(|p|u32::try_from(p).ok()) {PEERS.get_or_init(Default::default).lock().unwrap().insert(id,Peer{pid,uid:c.uid()});}}
  Self(id)
 }
}
impl Drop for PeerGuard {fn drop(&mut self){if let Some(p)=PEERS.get(){p.lock().unwrap().remove(&self.0);}}}
fn peer(id:Uuid)->anyhow::Result<Peer>{PEERS.get_or_init(Default::default).lock().unwrap().get(&id).copied().ok_or_else(||anyhow::anyhow!("missing kernel peer"))}
fn start(pid:u32)->anyhow::Result<u64>{let raw=std::fs::read_to_string(format!("/proc/{pid}/stat"))?;Ok(raw.rsplit_once(')').ok_or_else(||anyhow::anyhow!("stat"))?.1.split_whitespace().nth(19).ok_or_else(||anyhow::anyhow!("ticks"))?.parse()?)}
fn protected(attempt:Uuid)->anyhow::Result<serde_json::Value>{
 let root=std::path::Path::new("/var/lib/philotic/memory-hot-restore-approvals");
 for d in root.ancestors(){let m=std::fs::symlink_metadata(d)?;anyhow::ensure!(m.is_dir()&&m.uid()==0&&m.mode()&0o022==0,"approval parent custody");}
 let mut f=std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(root.join(format!("{attempt}.json")))?;
 let a=f.metadata()?;anyhow::ensure!(a.is_file()&&a.uid()==0&&a.nlink()==1&&a.mode()&0o022==0&&a.len()<=16384,"approval custody");
 let mut bytes=Vec::new();f.by_ref().take(16385).read_to_end(&mut bytes)?;let b=f.metadata()?;
 anyhow::ensure!((a.dev(),a.ino(),a.size(),a.mtime(),a.mtime_nsec(),a.ctime(),a.ctime_nsec())==(b.dev(),b.ino(),b.size(),b.mtime(),b.mtime_nsec(),b.ctime(),b.ctime_nsec()),"approval changed");Ok(serde_json::from_slice(&bytes)?)
}
pub(super) struct Approval { value:serde_json::Value }
pub(super) fn authorize(connection:Uuid,identity:&Option<GuestIdentity>,q:&philotic_client::HotMemoryRestoreRequest)->anyhow::Result<Approval>{
 let p=peer(connection)?;anyhow::ensure!(p.uid==999,"exact local principal; web UID exception forbidden");
 anyhow::ensure!(!q.attempt_id.is_nil(),"fresh attempt required");
 let a=protected(q.attempt_id)?;let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
 anyhow::ensure!(a["schema"]=="memory-hot-restore-approval/v1"&&a["attempt_id"]==q.attempt_id.to_string()&&a["owner"]=="agent-beacon-01"&&a["operator_pid"]==p.pid&&a["operator_start_ticks"].as_u64()==Some(start(p.pid)?)&&a["uid"]==999&&a["expires_at"]==q.expires_at&&a["not_before"].as_u64().is_some_and(|n|n<=now)&&now<q.expires_at&&a["approval_reference"]==q.approval_reference&&a["expected_rules_sha256"]==q.expected_rules_sha256&&a["save_disabled"]==true,"approval binding");
 anyhow::ensure!(q.reconcile || a["expected_config_sha256"]==q.expected_config_sha256,"approval config binding");
 anyhow::ensure!(identity.as_ref().is_some_and(|i|i.role=="operator"&&a["operator_guest_id"]==i.guest_id&&i.guest_id.starts_with("agent-beacon-01:priti-memory-save-restore-")),"owner operator binding");
 Ok(Approval{value:a})
}
impl Approval {pub(super) fn before(&self)->&str{self.value["expected_config_sha256"].as_str().unwrap_or("")} pub(super) fn membrane(&self,connection:Uuid)->anyhow::Result<()> {let p=peer(connection)?;anyhow::ensure!(p.uid==999&&self.value["membrane_pid"]==p.pid&&self.value["membrane_start_ticks"].as_u64()==Some(start(p.pid)?),"exact membrane kernel principal");Ok(())}}
pub(super) fn membrane_peer(connection:Uuid)->bool{peer(connection).is_ok_and(|p|p.uid==999)}

#[cfg(test)]mod tests {
 use super::*;
 #[test]fn web_uid_exception_cannot_use_hot_restore(){let id=Uuid::new_v4();PEERS.get_or_init(Default::default).lock().unwrap().insert(id,Peer{pid:1,uid:100});let q=philotic_client::HotMemoryRestoreRequest{expected_config_sha256:String::new(),expected_rules_sha256:String::new(),reviewed_backup_json:String::new(),attempt_id:Uuid::new_v4(),approval_reference:"not authority".into(),expires_at:1,reconcile:false};assert!(authorize(id,&None,&q).is_err());PEERS.get().unwrap().lock().unwrap().remove(&id);}
 #[test]fn absent_kernel_peer_is_not_a_registration_proof(){assert!(!membrane_peer(Uuid::new_v4()));}
}
