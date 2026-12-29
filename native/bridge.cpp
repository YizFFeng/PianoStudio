#include "sfizz.h"
#include <cstdio>
#include <new>
#include <cstring>
struct Engine {sfizz_synth_t* s; char err[512]{};};
extern "C" {
Engine* ps_init(int hz) noexcept {
 try{
 auto p=new(std::nothrow) Engine{nullptr};
 if(!p)return nullptr;
 p->s=sfizz_create_synth();
 if(!p->s){delete p;return nullptr;}
 sfizz_set_sample_rate(p->s,float(hz));
 sfizz_set_samples_per_block(p->s,1024);
 sfizz_set_preload_size(p->s,2000000);
 return p;
 }catch(...){return nullptr;}
}
int ps_load(Engine*p,const char*file,const char*text) noexcept {
 try {
 if(!(text?sfizz_load_string(p->s,file,text):sfizz_load_file(p->s,file))){snprintf(p->err,sizeof p->err,"SFZ load failed: %s",file);return 0;}
 auto n=sfizz_get_num_regions(p->s);
 auto m=sfizz_get_num_preloaded_samples(p->s);
 char* u=sfizz_get_unknown_opcodes(p->s);
 snprintf(p->err,sizeof p->err,"regions=%d preloaded=%zu unknown=[%s]",n,m,u?u:"");
 const bool builtin=std::strcmp(file,"Play.sfz")==0;
 bool ok=n>0 && m>0 && (!builtin || ((n==88 && m==61)||(n==176 && m==149))) && (!u||!*u);
 if(u)sfizz_free_memory(u);
 return ok;
 }catch(...){snprintf(p->err,sizeof p->err,"sfizz exception on load");return 0;}
}
const char* ps_info(Engine*p){return p->err;}
void ps_event(Engine*p,int op,int k,int v){
 if(op==9)sfizz_send_note_on(p->s,0,k,v);
 else if(op==8)sfizz_send_note_off(p->s,0,k,v);
 else if(op==11)sfizz_send_cc(p->s,0,k,v);
 else sfizz_all_sound_off(p->s);
}
void ps_render(Engine*p,float*l,float*r,int n){float* b[]={l,r};sfizz_render_block(p->s,b,2,n);}
void ps_free(Engine*p){sfizz_free(p->s);delete p;}
}

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <commdlg.h>
extern "C" int ps_pick(uintptr_t owner,wchar_t* dest,unsigned size) noexcept {
 OPENFILENAMEW w{};
 w.lStructSize=sizeof(w);w.hwndOwner=reinterpret_cast<HWND>(owner);
 w.lpstrFile=dest;w.nMaxFile=size;
 w.lpstrFilter=L"SFZ instrument (*.sfz)\0*.sfz\0\0";
 w.Flags=OFN_FILEMUSTEXIST|OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR|OFN_EXPLORER;
 if(!GetOpenFileNameW(&w))return CommDlgExtendedError()? -1 : 0;
 return static_cast<int>(wcslen(dest));
}
