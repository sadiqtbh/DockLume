using System;
using System.IO;
using System.Reflection;
using System.Diagnostics;
using System.Security.Cryptography;
using System.Windows.Forms;
[assembly: AssemblyTitle("Docklume")]
[assembly: AssemblyProduct("Docklume")]
[assembly: AssemblyCompany("Yeasin Arafat Sadiq")]
[assembly: AssemblyVersion("1.1.7.0")]
class Launcher {
 [STAThread] static void Main() {
  try {
   string revision;
   using(var sha=SHA256.Create()) using(var self=File.OpenRead(Assembly.GetExecutingAssembly().Location)) {revision=BitConverter.ToString(sha.ComputeHash(self)).Replace("-", "").Substring(0,16);}
   string folder=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Docklume","runtime-1.1.7-"+revision);
   Directory.CreateDirectory(folder);
   using(var gate=new System.Threading.Mutex(false,"Local\\Docklume.Unpack")) {
    try {gate.WaitOne();} catch(System.Threading.AbandonedMutexException) {}
    try {
     foreach(string name in new[]{"docklume.exe","docklume-settings.exe","docklume-island.exe","WebView2Loader.dll","LICENSE","THIRD-PARTY-NOTICES.txt"}) {
      using(Stream input=Assembly.GetExecutingAssembly().GetManifestResourceStream(name)) {
       using(var memory=new MemoryStream()) {
        input.CopyTo(memory); byte[] bytes=memory.ToArray();string file=Path.Combine(folder,name);
        bool same=false;
        if(File.Exists(file)) using(var sha=SHA256.Create()) using(var existing=File.OpenRead(file)) {same=Convert.ToBase64String(sha.ComputeHash(existing))==Convert.ToBase64String(sha.ComputeHash(bytes));}
        if(!same) {string temp=file+".tmp";File.WriteAllBytes(temp,bytes);if(File.Exists(file))File.Delete(file);File.Move(temp,file);}
       }
      }
     }
    } finally {gate.ReleaseMutex();}
   }
   Process.Start(new ProcessStartInfo(Path.Combine(folder,"docklume-settings.exe")){WorkingDirectory=folder,UseShellExecute=true});
  } catch(Exception error) {MessageBox.Show("Docklume could not start.\n\n"+error.Message,"Docklume",MessageBoxButtons.OK,MessageBoxIcon.Error);}
 }
}

