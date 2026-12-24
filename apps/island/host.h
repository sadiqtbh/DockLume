#pragma once
#include <windows.h>
#include <string>
#include <map>
#include <cwchar>
#include <cstdlib>
#include "defaults.h"
static std::wstring storage(){wchar_t b[32768]{};GetEnvironmentVariableW(L"APPDATA",b,32768);std::wstring p=std::wstring(b)+L"\\Docklume";CreateDirectoryW(p.c_str(),nullptr);return p;}
static std::wstring ini(){return storage()+L"\\island.ini";}
static PCWSTR Wh_GetStringSetting(PCWSTR name){wchar_t b[8192]{};auto i=defaults.find(name);GetPrivateProfileStringW(L"Settings",name,i==defaults.end()?L"":i->second.c_str(),b,8192,ini().c_str());return _wcsdup(b);}
static void Wh_FreeStringSetting(PCWSTR p){free((void*)p);}
static int Wh_GetIntSetting(PCWSTR n){auto p=Wh_GetStringSetting(n);int v=_wtoi(p);Wh_FreeStringSetting(p);return v;}
static int Wh_GetIntValue(PCWSTR n,int d){return GetPrivateProfileIntW(L"State",n,d,(storage()+L"\\island-state.ini").c_str());}
static BOOL Wh_SetIntValue(PCWSTR n,int v){return WritePrivateProfileStringW(L"State",n,std::to_wstring(v).c_str(),(storage()+L"\\island-state.ini").c_str());}
static BOOL Wh_GetModStoragePath(PWSTR b,size_t count){auto s=storage();if(s.size()+1>count)return FALSE;wcscpy_s(b,count,s.c_str());return TRUE;}
#define Wh_Log(...) ((void)0)
