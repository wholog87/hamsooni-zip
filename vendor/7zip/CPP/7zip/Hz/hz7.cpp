// Added by the Hamsooni Zip project, 2026-11: thin C adapter over the 7-Zip decoder (extract only, no network).
// 햄순이zip: 7-Zip 읽기 엔진 어댑터 (Rust 에서 호출). 7-Zip 의 LGPL/unRAR 라이선스 소스를 정적으로 묶어 쓴다(개인 사용).
#include "../../Common/Common.h"
#include "../../Common/MyWindows.h"
#include "../../Common/MyInitGuid.h"
#include "../ICoder.h"
#include "../Common/CreateCoder.h"
#include "../../Common/MyCom.h"
#include "../../Common/MyString.h"
#include "../../Common/UTFConvert.h"
#include "../../Windows/PropVariant.h"
#include "../Archive/IArchive.h"
#include "../IPassword.h"
#include "../PropID.h"
#include "hz7.h"
#include "../../../C/7zVersion.h"

// ArchiveExports.cpp 가 참조하는 클래스 ID (INITGUID 가 켜진 이 파일에서 정의)
Z7_DEFINE_GUID(CLSID_CArchiveHandler, k_7zip_GUID_Data1, k_7zip_GUID_Data2, k_7zip_GUID_Data3_Common, 0x10, 0x00, 0x00, 0x01, 0x10, 0x00, 0x00, 0x00);

#include <string.h>
#include <vector>
#include <string>
#include <mutex>

STDAPI CreateArchiver(const GUID *clsid, const GUID *iid, void **outObject);
STDAPI GetHandlerProperty2(UInt32 formatIndex, PROPID propID, PROPVARIANT *value);
STDAPI GetNumberOfFormats(UINT32 *numFormats);

using namespace NWindows;

// 햄순이zip: C++ 예외(메모리 부족 std::bad_alloc·CNewException 등)가 extern "C" 경계를 넘어 Rust 로 가면
// 되감을 수 없어 프로세스가 말없이 끝난다 → 경계 함수마다 잡아서 오류 값으로 돌려준다 (잡은 뒤 Rust 가 오류로 알림)
#define HZ7_TRY try {
#define HZ7_CATCH(...) } catch (...) { __VA_ARGS__ }

// ---------------------------------------------------------------- 입력 스트림 (Rust 의 read(pos) 로 구현)
Z7_class_final(CRsInStream) :
  public IInStream,
  public IStreamGetSize,
  public CMyUnknownImp
{
public:
  Z7_COM_UNKNOWN_IMP_3(IInStream, ISequentialInStream, IStreamGetSize)
  Z7_IFACE_COM7_IMP(ISequentialInStream)
  Z7_IFACE_COM7_IMP(IInStream)
  Z7_IFACE_COM7_IMP(IStreamGetSize)
public:
  hz7_stream s;
  UInt64 pos;
  CRsInStream(const hz7_stream &st) : s(st), pos(0) {}
};

Z7_COM7F_IMF(CRsInStream::Read(void *data, UInt32 size, UInt32 *processedSize))
{
  if (processedSize) *processedSize = 0;
  if (pos >= s.size || size == 0) return S_OK;
  UInt64 left = s.size - pos;
  if (size > left) size = (UInt32)left;
  UInt32 got = 0;
  if (s.read(s.user, pos, data, size, &got) != 0) return E_FAIL;
  pos += got;
  if (processedSize) *processedSize = got;
  return S_OK;
}

Z7_COM7F_IMF(CRsInStream::Seek(Int64 offset, UInt32 origin, UInt64 *newPosition))
{
  Int64 base;
  switch (origin) {
    case 0: base = 0; break;
    case 1: base = (Int64)pos; break;
    case 2: base = (Int64)s.size; break;
    default: return STG_E_INVALIDFUNCTION;
  }
  Int64 np = base + offset;
  if (np < 0) return (HRESULT)0x80070083L; // HRESULT_WIN32_ERROR_NEGATIVE_SEEK
  pos = (UInt64)np;
  if (newPosition) *newPosition = pos;
  return S_OK;
}

Z7_COM7F_IMF(CRsInStream::GetSize(UInt64 *size))
{
  *size = s.size;
  return S_OK;
}

// ---------------------------------------------------------------- 열기 콜백 (암호 질의 기록)
Z7_class_final(COpenCb) :
  public IArchiveOpenCallback,
  public ICryptoGetTextPassword,
  public CMyUnknownImp
{
public:
  Z7_COM_UNKNOWN_IMP_2(IArchiveOpenCallback, ICryptoGetTextPassword)
  Z7_IFACE_COM7_IMP(IArchiveOpenCallback)
  Z7_IFACE_COM7_IMP(ICryptoGetTextPassword)
public:
  UString pw;
  bool havePw;
  bool asked;
  COpenCb() : havePw(false), asked(false) {}
};

Z7_COM7F_IMF(COpenCb::SetTotal(const UInt64 *, const UInt64 *)) { return S_OK; }
Z7_COM7F_IMF(COpenCb::SetCompleted(const UInt64 *, const UInt64 *)) { return S_OK; }
Z7_COM7F_IMF(COpenCb::CryptoGetTextPassword(BSTR *password))
{
  asked = true;
  if (!havePw) return E_ABORT;
  return StringToBstr(pw, password);
}

// ---------------------------------------------------------------- 형식 목록
struct CFmt {
  UInt32 index;
  AString name;
  GUID clsid;
  AString exts;           // 소문자, 공백 구분
  std::string sig;        // 단일/다중 서명 원본
  bool multi;
  UInt32 sigOffset;
  bool allowed;
};

static const char *const kAllowed[] = {
  "7z", "zip", "rar", "Rar5", "tar", "gzip", "bzip2", "xz", "zstd", "lzma", "Z", "Cab", "Lzh", "Arj", "wim", "Cpio",
  "Rpm", "Ar", "Xar", "Dmg", "Compound", "Chm", "VHD", "VHDX", "VMDK", "VDI", "QCOW", "Udf", "Iso", "FAT", "NTFS", "Ext",
  "HFS", "APFS", "SquashFS", "CramFS", "Nsis", "MsLZ", "Ppmd", "SWFc", "Sparse", "GPT", "MBR", "APM", "Mub", "lzma86", "Split", "Base64"
};

static std::vector<CFmt> g_fmts;
static std::string g_fmtNames;
static std::once_flag g_fmtsOnce;

// 형식 목록은 한 번만 채움
static void LoadFormats()
{
  std::call_once(g_fmtsOnce, [] {
  UINT32 n = 0;
  GetNumberOfFormats(&n);
  for (UINT32 i = 0; i < n; i++) {
    CFmt f;
    f.index = i; f.multi = false; f.sigOffset = 0; f.allowed = false;
    memset(&f.clsid, 0, sizeof(f.clsid));
    NCOM::CPropVariant p;
    if (GetHandlerProperty2(i, NArchive::NHandlerPropID::kName, &p) == S_OK && p.vt == VT_BSTR) {
      UString u = p.bstrVal; ConvertUnicodeToUTF8(u, f.name);
    }
    p.Clear();
    if (GetHandlerProperty2(i, NArchive::NHandlerPropID::kClassID, &p) == S_OK && p.vt == VT_BSTR && ::SysStringByteLen(p.bstrVal) == sizeof(GUID))
      memcpy(&f.clsid, p.bstrVal, sizeof(GUID));
    p.Clear();
    if (GetHandlerProperty2(i, NArchive::NHandlerPropID::kExtension, &p) == S_OK && p.vt == VT_BSTR) {
      UString u = p.bstrVal; AString a; ConvertUnicodeToUTF8(u, a); a.MakeLower_Ascii(); f.exts = a;
    }
    p.Clear();
    if (GetHandlerProperty2(i, NArchive::NHandlerPropID::kSignature, &p) == S_OK && p.vt == VT_BSTR)
      f.sig.assign((const char *)p.bstrVal, ::SysStringByteLen(p.bstrVal));
    p.Clear();
    if (f.sig.empty() && GetHandlerProperty2(i, NArchive::NHandlerPropID::kMultiSignature, &p) == S_OK && p.vt == VT_BSTR) {
      f.sig.assign((const char *)p.bstrVal, ::SysStringByteLen(p.bstrVal));
      f.multi = true;
    }
    p.Clear();
    if (GetHandlerProperty2(i, NArchive::NHandlerPropID::kSignatureOffset, &p) == S_OK && p.vt == VT_UI4) f.sigOffset = p.ulVal;
    for (size_t k = 0; k < sizeof(kAllowed) / sizeof(kAllowed[0]); k++)
      if (strcmp(kAllowed[k], f.name.Ptr()) == 0) f.allowed = true;
    g_fmts.push_back(f);
    g_fmtNames += f.name.Ptr(); g_fmtNames += ' ';
  }
  });
}

extern "C" const char *hz7_formats(void) { HZ7_TRY LoadFormats(); return g_fmtNames.c_str(); HZ7_CATCH(return "";) }

static bool SigMatches(const CFmt &f, const Byte *head, size_t headLen)
{
  if (f.sig.empty()) return false;
  const Byte *s = (const Byte *)f.sig.data();
  size_t n = f.sig.size();
  if (!f.multi) {
    return f.sigOffset + n <= headLen && memcmp(head + f.sigOffset, s, n) == 0;
  }
  size_t i = 0;
  while (i < n) {
    size_t l = s[i++];
    if (i + l > n) break;
    if (f.sigOffset + l <= headLen && memcmp(head + f.sigOffset, s + i, l) == 0) return true;
    i += l;
  }
  return false;
}

static bool ExtMatches(const CFmt &f, const AString &ext)
{
  if (ext.IsEmpty()) return false;
  AString e = f.exts;
  const char *p = e.Ptr();
  while (*p) {
    while (*p == ' ') p++;
    const char *q = p;
    while (*q && *q != ' ') q++;
    if ((size_t)(q - p) == (size_t)ext.Len() && memcmp(p, ext.Ptr(), q - p) == 0) return true;
    p = q;
  }
  return false;
}

// ---------------------------------------------------------------- 핸들
struct Hz {
  CMyComPtr<IInArchive> arc;
  CMyComPtr<IInStream> stream;
  AString fmt;
  AString pathBuf;
};

static HRESULT TryOpen(const CFmt &f, IInStream *stream, COpenCb *cb, CMyComPtr<IInArchive> &out)
{
  CMyComPtr<IInArchive> a;
  HRESULT r = CreateArchiver(&f.clsid, &IID_IInArchive, (void **)&a);
  if (r != S_OK || !a) return r ? r : E_FAIL;
  UInt64 start = 0; stream->Seek(0, 0, &start);
  const UInt64 maxCheck = 1 << 22;
  r = a->Open(stream, &maxCheck, cb);
  if (r == S_OK) { out = a; }
  else { a->Close(); }
  return r;
}

extern "C" void *hz7_open(const hz7_stream *s, const char *name_hint, const char *force_fmt, const char *password, int try_all,
                         char *fmt_out, int fmt_cap, int *err)
{
  HZ7_TRY
  LoadFormats();
  *err = 1;
  if (fmt_out && fmt_cap > 0) fmt_out[0] = 0;
  CMyComPtr<IInStream> stream = new CRsInStream(*s);
  COpenCb *cbRaw = new COpenCb;
  CMyComPtr<IArchiveOpenCallback> cbHold = cbRaw;
  if (password && *password) {
    AString pa(password); UString u;
    ConvertUTF8ToUnicode(pa, u);
    cbRaw->pw = u; cbRaw->havePw = true;
  }
  // 앞부분 읽기
  std::vector<Byte> head(65536 + 64);
  size_t headLen = 0;
  {
    uint32_t want = (uint32_t)(s->size < head.size() ? s->size : head.size());
    uint32_t got = 0;
    if (want && s->read(s->user, 0, head.data(), want, &got) == 0) headLen = got;
  }
  AString ext;
  if (name_hint) {
    const char *dot = strrchr(name_hint, '.');
    if (dot && dot[1]) { ext = dot + 1; ext.MakeLower_Ascii(); }
  }
  std::vector<int> cand;
  auto add = [&](int i) { for (size_t k = 0; k < cand.size(); k++) if (cand[k] == i) return; cand.push_back(i); };
  if (force_fmt && *force_fmt) {
    for (size_t i = 0; i < g_fmts.size(); i++)
      if (strcmp(g_fmts[i].name.Ptr(), force_fmt) == 0) add((int)i);
  } else {
    for (size_t i = 0; i < g_fmts.size(); i++)
      if (g_fmts[i].allowed && SigMatches(g_fmts[i], head.data(), headLen)) add((int)i);
    for (size_t i = 0; i < g_fmts.size(); i++)
      if (g_fmts[i].allowed && ExtMatches(g_fmts[i], ext)) add((int)i);
    if (try_all)
      for (size_t i = 0; i < g_fmts.size(); i++)
        if (g_fmts[i].allowed && g_fmts[i].sig.empty()) add((int)i);
  }
  bool sawPw = false, sawOther = false;
  for (size_t c = 0; c < cand.size(); c++) {
    const CFmt &f = g_fmts[cand[c]];
    CMyComPtr<IInArchive> a;
    cbRaw->asked = false;
    HRESULT r = TryOpen(f, stream, cbRaw, a);
    if (r == S_OK) {
      // 일부 형식은 비어 있는 결과로 '성공'하므로 항목 수 0 인 비신뢰 형식은 건너뜀
      Hz *h = new Hz;
      h->arc = a; h->stream = stream; h->fmt = f.name;
      if (fmt_out && fmt_cap > 0) { strncpy(fmt_out, f.name.Ptr(), fmt_cap - 1); fmt_out[fmt_cap - 1] = 0; }
      *err = 0;
      return h;
    }
    if (cbRaw->asked) { sawPw = true; }
    else if (r != S_FALSE) sawOther = true;
  }
  if (sawPw) *err = cbRaw->havePw ? 3 : 2;
  else if (sawOther && cand.size() == 1) *err = 4;
  else *err = 1;
  return NULL;
  HZ7_CATCH(*err = 1; return NULL;)
}

extern "C" uint32_t hz7_count(void *hh)
{
  HZ7_TRY
  Hz *h = (Hz *)hh; UInt32 n = 0;
  if (h->arc->GetNumberOfItems(&n) != S_OK) return 0;
  return n;
  HZ7_CATCH(return 0;)
}

static bool GetBool(IInArchive *a, UInt32 i, PROPID id, bool def = false)
{
  NCOM::CPropVariant p;
  if (a->GetProperty(i, id, &p) != S_OK) return def;
  if (p.vt == VT_BOOL) return p.boolVal != VARIANT_FALSE;
  return def;
}

extern "C" int hz7_get_item(void *hh, uint32_t idx, hz7_item *out)
{
  HZ7_TRY
  Hz *h = (Hz *)hh; IInArchive *a = h->arc;
  memset(out, 0, sizeof(*out));
  out->size = UINT64_MAX; out->mtime_unix = INT64_MIN;
  {
    NCOM::CPropVariant p;
    if (a->GetProperty(idx, kpidPath, &p) == S_OK && p.vt == VT_BSTR) {
      UString u = p.bstrVal; ConvertUnicodeToUTF8(u, h->pathBuf);
    } else h->pathBuf.Empty();
    out->path = h->pathBuf.Ptr();
  }
  out->isdir = GetBool(a, idx, kpidIsDir) ? 1 : 0;
  out->encrypted = GetBool(a, idx, kpidEncrypted) ? 1 : 0;
  if (GetBool(a, idx, kpidIsAnti) || GetBool(a, idx, kpidIsAltStream)) out->skip = 1;
  {
    NCOM::CPropVariant p;
    if (a->GetProperty(idx, kpidSize, &p) == S_OK) {
      if (p.vt == VT_UI8) out->size = p.uhVal.QuadPart;
      else if (p.vt == VT_UI4) out->size = p.ulVal;
      else if (out->isdir) out->size = 0;
    } else if (out->isdir) out->size = 0;
  }
  {
    NCOM::CPropVariant p;
    if (a->GetProperty(idx, kpidPackSize, &p) == S_OK) {
      if (p.vt == VT_UI8) out->packsize = p.uhVal.QuadPart; else if (p.vt == VT_UI4) out->packsize = p.ulVal;
    }
  }
  {
    NCOM::CPropVariant p;
    if (a->GetProperty(idx, kpidAttrib, &p) == S_OK && p.vt == VT_UI4) out->attrib = p.ulVal;
  }
  UInt32 posix = 0;
  {
    NCOM::CPropVariant p;
    if (a->GetProperty(idx, kpidPosixAttrib, &p) == S_OK && p.vt == VT_UI4) posix = p.ulVal;
    else if ((out->attrib & 0x8000) != 0) posix = out->attrib >> 16;
  }
  if ((posix & 0170000) == 0120000) out->islink = 1;
  if (out->attrib & 0x400) out->islink = 1;   // FILE_ATTRIBUTE_REPARSE_POINT
  {
    NCOM::CPropVariant p;
    if (a->GetProperty(idx, kpidSymLink, &p) == S_OK && p.vt == VT_BSTR && p.bstrVal && p.bstrVal[0]) out->islink = 1;
    p.Clear();
    if (a->GetProperty(idx, kpidHardLink, &p) == S_OK && p.vt == VT_BSTR && p.bstrVal && p.bstrVal[0]) out->islink = 1;
  }
  {
    NCOM::CPropVariant p;
    if (a->GetProperty(idx, kpidMTime, &p) == S_OK && p.vt == VT_FILETIME) {
      UInt64 t = ((UInt64)p.filetime.dwHighDateTime << 32) | p.filetime.dwLowDateTime;
      if (t) out->mtime_unix = (Int64)(t / 10000000ULL) - 11644473600LL;
    }
  }
  return 0;
  HZ7_CATCH(return 1;)
}

// ---------------------------------------------------------------- 풀기
Z7_class_final(COutStream) :
  public ISequentialOutStream,
  public CMyUnknownImp
{
public:
  Z7_COM_UNKNOWN_IMP_1(ISequentialOutStream)
  Z7_IFACE_COM7_IMP(ISequentialOutStream)
public:
  const hz7_sink *sink; uint32_t index; bool aborted;
  COutStream() : sink(NULL), index(0), aborted(false) {}
};

Z7_COM7F_IMF(COutStream::Write(const void *data, UInt32 size, UInt32 *processedSize))
{
  if (processedSize) *processedSize = 0;
  if (size && sink->write(sink->user, index, data, size) != 0) { aborted = true; return E_ABORT; }
  if (processedSize) *processedSize = size;
  return S_OK;
}

Z7_class_final(CExtractCb) :
  public IArchiveExtractCallback,
  public ICryptoGetTextPassword,
  public CMyUnknownImp
{
public:
  Z7_COM_QI_BEGIN2(IArchiveExtractCallback)
  Z7_COM_QI_ENTRY(ICryptoGetTextPassword)
  Z7_COM_QI_END
  Z7_COM_ADDREF_RELEASE
  Z7_IFACE_COM7_IMP(IProgress)
  Z7_IFACE_COM7_IMP(IArchiveExtractCallback)
  Z7_IFACE_COM7_IMP(ICryptoGetTextPassword)
public:
  const hz7_sink *sink; UString pw; bool havePw; bool aborted; bool wrongPw; bool otherErr;
  uint32_t cur; bool inItem;
  CExtractCb() : sink(NULL), havePw(false), aborted(false), wrongPw(false), otherErr(false), cur(0), inItem(false) {}
};

Z7_COM7F_IMF(CExtractCb::SetTotal(UInt64)) { return S_OK; }
Z7_COM7F_IMF(CExtractCb::SetCompleted(const UInt64 *)) { return aborted ? E_ABORT : S_OK; }

Z7_COM7F_IMF(CExtractCb::GetStream(UInt32 index, ISequentialOutStream **outStream, Int32 askExtractMode))
{
  *outStream = NULL;
  if (aborted) return E_ABORT;
  cur = index; inItem = false;
  if (askExtractMode != NArchive::NExtract::NAskMode::kExtract) return S_OK;
  if (sink->begin(sink->user, index) != 0) { aborted = true; return E_ABORT; }
  COutStream *o = new COutStream;
  o->sink = sink; o->index = index;
  CMyComPtr<ISequentialOutStream> hold = o;
  *outStream = hold.Detach();
  inItem = true;
  return S_OK;
}

Z7_COM7F_IMF(CExtractCb::PrepareOperation(Int32)) { return S_OK; }

Z7_COM7F_IMF(CExtractCb::SetOperationResult(Int32 opRes))
{
  if (inItem) {
    inItem = false;
    if (opRes == NArchive::NExtract::NOperationResult::kWrongPassword) wrongPw = true;
    else if (opRes != 0) otherErr = true;
    if (sink->end(sink->user, cur, opRes) != 0) { aborted = true; return E_ABORT; }
  }
  return S_OK;
}

Z7_COM7F_IMF(CExtractCb::CryptoGetTextPassword(BSTR *password))
{
  if (!havePw) { wrongPw = true; return E_ABORT; }
  return StringToBstr(pw, password);
}

// Hamsooni zip: when 1, the ZIP password (a Unicode string) is turned into CP949 bytes instead of UTF-8 bytes.
// Used only for the second try with old Windows archives whose Korean password was stored as CP949.
static thread_local bool g_hzPwCp949 = false;
extern "C" void hz7_set_zip_password_cp949(int on)
{
  HZ7_TRY
  g_hzPwCp949 = on != 0;
  HZ7_CATCH(return;)
}

extern "C" int hz7_zip_password_cp949()
{
  HZ7_TRY
  return g_hzPwCp949 ? 1 : 0;
  HZ7_CATCH(return 0;)
}

extern "C" int hz7_extract(void *hh, const uint32_t *idx, uint32_t n, const hz7_sink *sink, const char *password)
{
  HZ7_TRY
  Hz *h = (Hz *)hh;
  CExtractCb *cb = new CExtractCb;
  CMyComPtr<IArchiveExtractCallback> hold = cb;
  cb->sink = sink;
  if (password && *password) {
    AString pa(password); UString u; ConvertUTF8ToUnicode(pa, u); cb->pw = u; cb->havePw = true;
  }
  HRESULT r = h->arc->Extract(idx, n, 0, cb);
  if (cb->aborted) return 1;
  if (cb->wrongPw) return 2;
  if (r != S_OK || cb->otherErr) return 3;
  return 0;
  HZ7_CATCH(return 3;)
}

extern "C" void hz7_close(void *hh)
{
  HZ7_TRY
  Hz *h = (Hz *)hh;
  if (!h) return;
  if (h->arc) h->arc->Close();
  delete h;
  HZ7_CATCH(return;)
}
