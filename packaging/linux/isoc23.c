// ONNX Runtime comes compiled against glibc 2.38, whose headers give these
// functions new names. An older glibc has them under the old ones. The new ones
// also read 0b101, which nothing here writes.
#include <locale.h>
#include <stdlib.h>

long long strtoll_l(const char *, char **, int, locale_t);
unsigned long long strtoull_l(const char *, char **, int, locale_t);

long __isoc23_strtol(const char *s, char **end, int base) { return strtol(s, end, base); }
long long __isoc23_strtoll(const char *s, char **end, int base) { return strtoll(s, end, base); }
unsigned long __isoc23_strtoul(const char *s, char **end, int base) { return strtoul(s, end, base); }
unsigned long long __isoc23_strtoull(const char *s, char **end, int base) { return strtoull(s, end, base); }
long long __isoc23_strtoll_l(const char *s, char **end, int base, locale_t l) { return strtoll_l(s, end, base, l); }
unsigned long long __isoc23_strtoull_l(const char *s, char **end, int base, locale_t l) { return strtoull_l(s, end, base, l); }
