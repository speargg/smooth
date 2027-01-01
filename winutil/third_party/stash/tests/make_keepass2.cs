using System; using System.Collections.Generic; using KeePassLib; using KeePassLib.Keys; using KeePassLib.Security; using KeePassLib.Serialization; using KeePassLib.Interfaces;
// Makes data/keepass2.kdbx with KeePass 2's own code: mcs -r:KeePass.exe make_keepass2.cs && mono make_keepass2.exe data/keepass2.kdbx
class Small { static void Main(string[] a){
 var key=new CompositeKey(); key.AddUserKey(new KcpPassword("correct horse")); var pd=new PwDatabase(); pd.New(IOConnectionInfo.FromPath(a[0]),key); pd.RootGroup.Name="Database";
 pd.KdfParameters.SetUInt64("R",6000);
 var bin=new PwGroup(true,true,"Papierkorb",PwIcon.TrashBin); pd.RootGroup.AddGroup(bin,true); pd.RecycleBinUuid=bin.Uuid;
 var games=new PwGroup(true,true,"Games",PwIcon.Folder); pd.RootGroup.AddGroup(games,true);
 Func<PwGroup,string,string,string,string,string[],PwEntry> add=(g,t,u,p,url,more)=>{ var e=new PwEntry(true,true); e.Strings.Set("Title",new ProtectedString(false,t)); e.Strings.Set("UserName",new ProtectedString(false,u)); e.Strings.Set("Password",new ProtectedString(true,p)); e.Strings.Set("URL",new ProtectedString(false,url)); for(int i=0;i<more.Length;i+=2) e.Strings.Set(more[i],new ProtectedString(true,more[i+1])); g.AddEntry(e,true); e.LastModificationTime=new DateTime(2023,11,14,22,13,20,DateTimeKind.Utc); return e; };
 var no=new string[0]; var r=pd.RootGroup;
 var first=add(r,"Google","pat@gmail.com"," a\"b\\c,;\r\n<&amp;>é😀 ","https://accounts.google.com/",no);
 add(r,"Google","pat@work.example","pw-google-work","https://accounts.google.com/",no);
 add(r,"Google Cloud","pat@gmail.com","pw-cloud","https://console.cloud.google.com/",no);
 add(r,"Microsoft","pat@outlook.com","pw-ms","https://login.live.com/",no);
 add(r,"Microsoft","pat@work.example","pw-ms-work","https://login.microsoftonline.com/",no);
 add(r,"Discord","kit","pw-discord","https://discord.com/login",no);
 add(r,"Discord","kitalt","pw-discord-alt","https://discord.com/login",no);
 add(r,"PayPal","patty","pw-paypal","https://www.paypal.com/au",no);
 add(r,"Metamask","","pw-metamask","",no);
 add(games,"steam (main)","kit","pw-steam","https://store.steampowered.com/",new[]{"otp","otpauth://totp/Steam:kit?secret=JBSWY3DPEHPK3PXP&period=30&digits=5&issuer=Steam&encoder=steam"});
 add(games,"steam (alt)","kit2","pw-steam-alt","https://store.steampowered.com/",no);
 add(r,"GitHub","kit","pw-github","https://github.com/login",new[]{"TimeOtp-Secret-Base32","GEZDGNBVGY3TQOJQ","TimeOtp-Length","8","TimeOtp-Period","60","TimeOtp-Algorithm","HMAC-SHA-256"});
 add(r,"GitHub","kit","pw-github-old","https://github.com/login",new[]{"TOTP Seed","MFRGGZDFMZTWQ2LK","TOTP Settings","30;6"});
 add(r,"Two keys","sam","pw-two","",new[]{"otp","otpauth://totp/x?secret=NBSWY3DP","TOTP Seed","MFRGGZDF","TOTP Settings","30;6"});
 string id=first.Uuid.ToHexString();
 add(r,"Same as Google","{REF:U@I:"+id+"}","{REF:P@I:"+id+"}","",no);
 add(r,"Same, lower","x","{ref:p@i:"+id.ToLower()+"}","",no);
 add(r,"Borrowed by name","x","{REF:P@T:Google}","",no);
 add(r,"Gone","x","{REF:P@I:00112233445566778899AABBCCDDEEFF}","",no);
 add(bin,"Deleted","x","gone","",no);
 pd.Save(new NullStatusLogger()); } }
