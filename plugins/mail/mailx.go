// mailx：邮件插件二进制。daemon 每分钟收取近10分钟新邮件存文本并写通知队列；
// send 按联系人/邮箱发送。配置读同目录 config.json（控制台插件配置维护）。
package main

import (
	"crypto/tls"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/smtp"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/emersion/go-imap"
	"github.com/emersion/go-imap/client"
	"github.com/emersion/go-message/charset"
	"github.com/emersion/go-message/mail"
	"golang.org/x/text/encoding/simplifiedchinese"
)

type Config struct {
	ImapHost       string `json:"imap_host"`
	ImapPort       string `json:"imap_port"`
	SmtpHost       string `json:"smtp_host"`
	SmtpPort       string `json:"smtp_port"`
	Email          string `json:"email"`
	Password       string `json:"password"`
	ReceiveEnabled string `json:"receive_enabled"`
	Contacts       string `json:"contacts"`
}

func loadCfg() Config {
	b, _ := os.ReadFile("config.json")
	var c Config
	json.Unmarshal(b, &c)
	if c.ImapHost == "" { c.ImapHost = "imap.qq.com" }
	if c.ImapPort == "" { c.ImapPort = "993" }
	if c.SmtpHost == "" { c.SmtpHost = "smtp.qq.com" }
	if c.SmtpPort == "" { c.SmtpPort = "465" }
	return c
}

func contacts(c Config) map[string]string {
	m := map[string]string{}
	for _, line := range strings.Split(c.Contacts, "\n") {
		f := strings.Fields(strings.TrimSpace(line))
		if len(f) >= 2 { m[f[0]] = f[1] }
	}
	return m
}

type Mail struct {
	UID     uint32 `json:"uid"`
	From    string `json:"from"`
	Subject string `json:"subject"`
	Date    string `json:"date"`
	Body    string `json:"body"`
}

func fetchRecent(c Config) ([]Mail, error) {
	cl, err := client.DialTLS(net.JoinHostPort(c.ImapHost, c.ImapPort),
		&tls.Config{ServerName: c.ImapHost})
	if err != nil { return nil, err }
	defer cl.Logout()
	if err := cl.Login(c.Email, c.Password); err != nil { return nil, err }
	mbox, err := cl.Select("INBOX", true)
	if err != nil { return nil, err }
	if mbox.Messages == 0 { return nil, nil }
	criteria := imap.NewSearchCriteria()
	criteria.Since = time.Now().Add(-10 * time.Minute)
	uids, err := cl.UidSearch(criteria)
	if err != nil { return nil, err }
	if len(uids) == 0 { return nil, nil }
	sort.Slice(uids, func(i, j int) bool { return uids[i] < uids[j] })
	seq := new(imap.SeqSet)
	seq.AddNum(uids...)
	section := &imap.BodySectionName{}
	items := []imap.FetchItem{imap.FetchEnvelope, imap.FetchUid, section.FetchItem()}
	msgs := make(chan *imap.Message, 20)
	done := make(chan error, 1)
	go func() { done <- cl.UidFetch(seq, items, msgs) }()
	var out []Mail
	for msg := range msgs {
		m := Mail{UID: msg.Uid}
		if msg.Envelope != nil {
			m.Subject = msg.Envelope.Subject
			m.Date = msg.Envelope.Date.Format("2006-01-02 15:04:05")
			if len(msg.Envelope.From) > 0 {
				a := msg.Envelope.From[0]
				m.From = a.PersonalName + " <" + a.MailboxName + "@" + a.HostName + ">"
			}
		}
		if r := msg.GetBody(section); r != nil {
			mr, err := mail.CreateReader(r)
			if err != nil {
				fmt.Fprintln(os.Stderr, "parse reader:", err)
			} else {
				for {
					p, err := mr.NextPart()
					if err == io.EOF { break }
					if err != nil {
						fmt.Fprintln(os.Stderr, "parse part:", err)
						break
					}
					if h, ok := p.Header.(*mail.InlineHeader); ok {
						ct, params, _ := h.ContentType()
						fmt.Fprintln(os.Stderr, "part:", ct, params["charset"])
						if ct == "text/plain" && m.Body == "" {
							b, err := io.ReadAll(io.LimitReader(p.Body, 20000))
							if err != nil { fmt.Fprintln(os.Stderr, "read body:", err) }
							m.Body = string(b)
						} else if ct == "text/html" && m.Body == "" {
							b, _ := io.ReadAll(io.LimitReader(p.Body, 50000))
							m.Body = stripHTML(string(b))
						}
					} else {
						fmt.Fprintln(os.Stderr, "part: attachment/other")
					}
				}
			}
		}
		out = append(out, m)
	}
	return out, <-done
}

func statePath() string { return ".mailx_state.json" }

func pollOnce(c Config) {
	mails, err := fetchRecent(c)
	if err != nil {
		fmt.Fprintln(os.Stderr, "fetch:", err)
		return
	}
	seen := map[uint32]bool{}
	if b, err := os.ReadFile(statePath()); err == nil {
		var arr []uint32
		json.Unmarshal(b, &arr)
		for _, u := range arr { seen[u] = true }
	}
	var fresh []Mail
	for _, m := range mails {
		if !seen[m.UID] { fresh = append(fresh, m); seen[m.UID] = true }
	}
	if len(fresh) == 0 { return }
	os.MkdirAll("mails", 0o755)
	day := time.Now().Format("2006-01-02")
	f, _ := os.OpenFile(filepath.Join("mails", day+".txt"),
		os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o644)
	for _, m := range fresh {
		fmt.Fprintf(f, "==== %s | %s | %s ====\n%s\n\n", m.Date, m.From, m.Subject, m.Body)
	}
	f.Close()
	// 通知队列：agent 读取后 LLM 过滤压缩并 TTS 播报
	nf, _ := os.OpenFile("notify.jsonl", os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o644)
	for _, m := range fresh {
		b, _ := json.Marshal(m)
		nf.Write(append(b, '\n'))
	}
	nf.Close()
	var arr []uint32
	for u := range seen { arr = append(arr, u) }
	sort.Slice(arr, func(i, j int) bool { return arr[i] < arr[j] })
	if len(arr) > 500 { arr = arr[len(arr)-500:] }
	b, _ := json.Marshal(arr)
	os.WriteFile(statePath(), b, 0o644)
	fmt.Printf("new mails: %d\n", len(fresh))
}

func send(c Config) {
	var args struct {
		To      string `json:"to"`
		Subject string `json:"subject"`
		Body    string `json:"body"`
	}
	json.Unmarshal([]byte(os.Getenv("PLUGIN_ARGS")), &args)
	to := args.To
	if addr, ok := contacts(c)[to]; ok { to = addr }
	if !strings.Contains(to, "@") {
		fmt.Printf("没找到联系人「%s」，请先在插件配置里维护联系人列表\n", args.To)
		return
	}
	if args.Subject == "" { args.Subject = "来自小爱音箱的邮件" }
	msg := "From: " + c.Email + "\r\nTo: " + to + "\r\nSubject: " +
		encodeHeader(args.Subject) + "\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n" + args.Body
	addr := net.JoinHostPort(c.SmtpHost, c.SmtpPort)
	conn, err := tls.Dial("tcp", addr, &tls.Config{ServerName: c.SmtpHost})
	if err != nil { fmt.Println("发送失败:", err); return }
	cl, err := smtp.NewClient(conn, c.SmtpHost)
	if err != nil { fmt.Println("发送失败:", err); return }
	defer cl.Close()
	if err := cl.Auth(smtp.PlainAuth("", c.Email, c.Password, c.SmtpHost)); err != nil {
		fmt.Println("发送失败:", err); return
	}
	if err := cl.Mail(c.Email); err != nil { fmt.Println("发送失败:", err); return }
	if err := cl.Rcpt(to); err != nil { fmt.Println("发送失败:", err); return }
	w, err := cl.Data()
	if err != nil { fmt.Println("发送失败:", err); return }
	w.Write([]byte(msg))
	w.Close()
	cl.Quit()
	fmt.Printf("已发送给%s\n", args.To)
}

func encodeHeader(s string) string {
	// RFC2047 base64
	const tbl = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
	b := []byte(s)
	var out strings.Builder
	for i := 0; i < len(b); i += 3 {
		var v uint32
		n := 0
		for j := 0; j < 3 && i+j < len(b); j++ { v = v<<8 | uint32(b[i+j]); n++ }
		v <<= uint(8 * (3 - n))
		for j := 0; j < 4; j++ {
			if j <= n { out.WriteByte(tbl[(v>>uint(18-6*j))&63]) } else { out.WriteByte('=') }
		}
	}
	return "=?UTF-8?B?" + out.String() + "?="
}

var _ = strconv.Itoa

func init() {
	charset.RegisterEncoding("gb2312", simplifiedchinese.GBK)
	charset.RegisterEncoding("gbk", simplifiedchinese.GBK)
	charset.RegisterEncoding("gb18030", simplifiedchinese.GB18030)
}

func main() {
	c := loadCfg()
	cmd := ""
	if len(os.Args) > 1 { cmd = os.Args[1] }
	switch cmd {
	case "send":
		send(c)
	case "poll":
		pollOnce(c)
	default: // daemon
		for {
			c = loadCfg()
			if c.ReceiveEnabled != "false" && c.Email != "" {
				pollOnce(c)
			}
			time.Sleep(time.Minute)
		}
	}
}

func stripHTML(h string) string {
	var b strings.Builder
	inTag := false
	for _, r := range h {
		switch {
		case r == '<':
			inTag = true
		case r == '>':
			inTag = false
			b.WriteByte(' ')
		case !inTag:
			b.WriteRune(r)
		}
	}
	return strings.Join(strings.Fields(b.String()), " ")
}
