<#
 Local test of the Store package: signs a COPY of the unsigned .msix with a
 self-signed certificate whose subject is the package's Publisher, trusts that
 certificate for the current user only, and installs the copy. The unsigned
 upload file is never touched.

   test-msix.ps1 -Msix <unsigned.msix> -SignTool <signtool.exe> [-Install]
   test-msix.ps1 -Remove     # uninstalls the test package, removes the test certificate

 Windows only accepts a signed package whose certificate is trusted for the
 whole PC (LocalMachine\TrustedPeople), which needs an elevated shell: run
 this script elevated, with the Install switch. Without administrator rights,
 turn on Developer Mode and register the unpacked package instead:
   makeappx unpack /p DockLume_1.1.2.0_x64.msix /d loose ; del loose\AppxBlockMap.xml
   Add-AppxPackage -Register loose\AppxManifest.xml
#>
param([string]$Msix,[string]$SignTool,[switch]$Install,[switch]$Remove,[string]$Publisher='CN=42683705-77A3-4926-B643-880FAE119BE9')
$ErrorActionPreference='Stop'
$friendly='Docklume MSIX test (remove after testing)'
$thumbFile=Join-Path $env:TEMP 'docklume-msix-test.thumbprint'
if($Remove){
 Get-AppxPackage YeasinArafatSadiq.DockLume | Remove-AppxPackage
 # The copy in TrustedPeople carries no friendly name, so go by thumbprint.
 if(Test-Path $thumbFile){
  $thumb=(Get-Content $thumbFile).Trim()
  Get-ChildItem Cert:\CurrentUser\My,Cert:\CurrentUser\TrustedPeople,Cert:\LocalMachine\TrustedPeople -ErrorAction SilentlyContinue | Where-Object Thumbprint -eq $thumb | ForEach-Object { Remove-Item $_.PSPath -Force }
  Remove-Item $thumbFile -Force
 }
 return
}
$cert=New-SelfSignedCertificate -Type Custom -Subject $Publisher -FriendlyName $friendly -KeyUsage DigitalSignature -KeyAlgorithm RSA -KeyLength 2048 -HashAlgorithm SHA256 -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddDays(14) -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3','2.5.29.19={text}')
$cert.Thumbprint | Set-Content $thumbFile
$signed=[IO.Path]::ChangeExtension($Msix,'test-signed.msix')
Copy-Item -LiteralPath $Msix -Destination $signed -Force
& $SignTool sign /fd SHA256 /sha1 $cert.Thumbprint $signed
if($LASTEXITCODE){throw 'signtool failed'}
$cer=[IO.Path]::ChangeExtension($signed,'cer'); Export-Certificate -Cert $cert -FilePath $cer | Out-Null
$store=if(([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrator')){'Cert:\LocalMachine\TrustedPeople'}else{'Cert:\CurrentUser\TrustedPeople'}
Import-Certificate -FilePath $cer -CertStoreLocation $store | Out-Null
if($Install){Add-AppxPackage -Path $signed}
Write-Host "Signed test copy: $signed"
