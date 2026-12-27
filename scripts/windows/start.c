extern int main(int argc, char** argv);
__declspec(dllimport) void __stdcall ExitProcess(unsigned int);
int _fltused=0;
unsigned int _tls_index;
#pragma section(".tls",read,write)
#pragma section(".tls$ZZZ",read,write)
#pragma section(".CRT$XLA",read)
#pragma section(".CRT$XLZ",read)
#pragma section(".CRT$XCA",read)
#pragma section(".CRT$XCZ",read)
#pragma section(".rdata$T",read)
typedef void (*init)(void);
__declspec(allocate(".tls")) unsigned char tls_start=0;
__declspec(allocate(".tls$ZZZ")) unsigned char tls_end=0;
__declspec(allocate(".CRT$XLA")) const init callbacks_start[]={0};
__declspec(allocate(".CRT$XLZ")) const init callbacks_end[]={0};
__declspec(allocate(".CRT$XCA")) const init init_start[]={0};
__declspec(allocate(".CRT$XCZ")) const init init_end[]={0};
__declspec(allocate(".rdata$T")) const struct {void *lo,*hi; unsigned int *index; const init *callbacks; unsigned int zero, flags;} _tls_used = { &tls_start,&tls_end,&_tls_index,callbacks_start+1,0,0};
#pragma comment(linker,"/include:_tls_used")
#pragma comment(linker,"/include:callbacks_end")
static void initialize(void){
 for(const init* p=init_start+1;p<init_end;p++) if (*p) (*p)();
}
#ifdef LUMA_DLL
// Static TLS uses the PE TLS directory above. The loader calls its TLS
// callbacks automatically. Only process attach runs the CRT initializer list.
int __stdcall DllMainCRTStartup(void* module, unsigned int reason, void* reserved){
 (void)module;
 (void)reserved;
 if(reason==1) initialize();
 return 1;
}
#else
void mainCRTStartup(void){
 initialize();
 char* argv[]={0}; ExitProcess(main(0,argv));
}
#endif
