#include <windows.h>
#include <cstdlib>
BOOL WhTool_ModInit();
void WhTool_ModSettingsChanged();
void WhTool_ModUninit();
int WINAPI wWinMain(HINSTANCE,HINSTANCE,PWSTR,int){
    HANDLE mutex=CreateMutexW(nullptr,FALSE,L"Local\\Docklume.NativeIsland");
    DWORD mutexError=GetLastError();
    if(!mutex)return (int)mutexError;
    if(mutexError==ERROR_ALREADY_EXISTS)return 0;
    HANDLE stop=CreateEventW(nullptr,TRUE,FALSE,L"Local\\Docklume.Island.Stop");
    HANDLE reload=CreateEventW(nullptr,FALSE,FALSE,L"Local\\Docklume.Island.Reload");
    if(!stop || !reload) return (int)GetLastError();
    ResetEvent(stop);
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if(!WhTool_ModInit())return 1;
    wchar_t pidText[32]{};GetEnvironmentVariableW(L"DOCKLUME_PARENT_PID",pidText,32);
    HANDLE parent=OpenProcess(SYNCHRONIZE,FALSE,_wtoi(pidText));
    HANDLE events[]={stop,reload,parent};
    for(;;){DWORD r=WaitForMultipleObjects(parent?3:2,events,FALSE,INFINITE);if(r==WAIT_OBJECT_0 || r==WAIT_OBJECT_0+2)break;if(r==WAIT_OBJECT_0+1)WhTool_ModSettingsChanged();else break;}
    WhTool_ModUninit();CloseHandle(reload);CloseHandle(stop);CloseHandle(mutex);return 0;
}
